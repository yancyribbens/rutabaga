const PROTOCOL_VERSION: u32 = 70015;

use rutabaga::hash_tracker::HashTracker;
use rutabaga::consensus_encoding_file::EncodingFile;
use rutabaga::file_entry::outs_entry::Outs;
use rutabaga::spent_file::SpentFile;

use std::io::{BufReader, Write};
use std::path::Path;
use std::{env, fs, process};

use bitcoin::consensus::{encode, Decodable};
use bitcoin::hashes::Hash;
use bitcoin::key::Keypair;
use bitcoin::p2p::message::{NetworkMessage, RawNetworkMessage};
use bitcoin::p2p::message_blockdata::{GetHeadersMessage, Inventory};
use bitcoin::p2p::{self, address, message_network};
use bitcoin::secp256k1::rand::Rng;
use bitcoin::secp256k1::{Secp256k1, SecretKey};
use bitcoin::{BlockHash, Network, OutPoint, ScriptBuf, TxOut};
use log::{debug, error, info, trace};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream};
use std::time::{SystemTime, UNIX_EPOCH};

use bitcoin::p2p::message_blockdata::BlockLocator;
use bitcoin::p2p::message_blockdata::LocatableBlocks;

pub fn script_grep<'a>(
    script_pubkey: &'a ScriptBuf,
    block: &'a bitcoin::Block,
) -> Vec<(OutPoint, TxOut)> {
    let mut ret = vec![];
    // ignore first transaction in block as coin-base
    for tx in block.txdata.iter().skip(1) {
        for (i, output) in tx.output.iter().enumerate() {
            if output.script_pubkey == *script_pubkey {
                let vout: u32 = i.try_into().unwrap();
                let outpoint = OutPoint { vout, txid: tx.compute_txid() };
                ret.push((outpoint, output.clone()))
            }
        }
    }
    ret
}

pub fn outpoint_grep(stored_outs: Vec<(OutPoint, TxOut)>, block: &bitcoin::Block) -> Vec<OutPoint> {
    let stored_outpoints: Vec<_> = stored_outs.iter().map(|(outpoint, _)| *outpoint).collect();
    let mut spent_outs = vec![];
    for tx in block.txdata.iter().skip(1) {
        for input in tx.input.iter() {
            let outpoint = input.previous_output;
            let vout = outpoint.vout;
            let txid = outpoint.txid;
            let bitcoin_outpoint = bitcoin::OutPoint { txid, vout };
            if stored_outpoints.contains(&bitcoin_outpoint) {
                spent_outs.push(bitcoin_outpoint);
            }
        }
    }
    spent_outs
}

fn read_pubkey_from_file(keys_file_path: &str) -> ScriptBuf {
    let s = Secp256k1::new();
    let bytes: Vec<u8> =
        fs::read(keys_file_path).expect("the env var RUTABAGA_KEY_FILE should be readable");
    let sk = SecretKey::from_slice(&bytes).unwrap();
    let kp = Keypair::from_secret_key(&s, &sk);
    ScriptBuf::new_p2tr(&s, kp.x_only_public_key().0, None)
}

fn build_headers_request(locator: BlockLocator) -> RawNetworkMessage {
    let stop_hash: BlockHash = BlockHash::from_slice(&[0; 32]).unwrap();

    let get_headers_msg = GetHeadersMessage {
        version: PROTOCOL_VERSION,
        locator_hashes: locator,
        stop_hash,
    };

    RawNetworkMessage::new(
        bitcoin::Network::Signet.magic(),
        NetworkMessage::GetHeaders(get_headers_msg),
    )
}

// expected workflow:
// --- handshake ---
// 1) Send a version message to host
//    // TODO the height should be sent instead of always zero.
// 2) Handle response from version message
// 3) Send Verack in respons to version message
// 4) Handle Verack message from host
//  --- ibd ---
// 5) Lookup the last hash received with HashTracker and send that to host
//    // TODO the locator should be a list of hashes.  Currently only sending
//    the first hash is fine when starting from zero, but, if a fork happend
//    this causes the host to start transmitting again from the beginning.
// 6) Send GetHeadersMessage with last hash (for IBD this will be the genesis block)
// 7) Handle the Headers respons from host.  If the headers response is empty then we are up to
//    date.  If it is not, then push headers into queue
// 8) Send GetData with the list of headers from (7) which will be in 2k size chunks
// 9) Handle the reply from GetData which is a Block corresponding to each hash header sent in (8)
//    Remove the header from the queue created in (7) until there is none left, then send a
//    getheader with the last one recieved
//  10) repeat step (7) - Handle Headers adding them to queue
//  11) repeat step (8) - Send GetData
//  12) repeat until the reply to GetHeadersMessage is empty set meaning sync is complete.
async fn connect(
    network: Network,
    address: SocketAddr,
    spend_script: &ScriptBuf,
    outs_path: &Path,
    spent_path: &Path,
    tracker_path: &Path,
) -> std::io::Result<()> {
    let mut hash_tracker = HashTracker::new(tracker_path);
    let mut outs_file = EncodingFile::new(outs_path);
    let mut spent_file = SpentFile::new(spent_path);
    let mut handshake_complete = false;
    let mut recieved_version_msg = false;

    let version_message = build_version_message(address);
    let first_message = RawNetworkMessage::new(network.magic(), version_message);

    let mut blockhash_queue = vec![];
    let mut decoding_fails: u64 = 0;
    if let Ok(mut stream) = TcpStream::connect(address) {
        // TODO replace encode::serialize with encode_to_writer()
        // bitcoin::encoding::encode_to_writer(&first_message, &stream).unwrap();
        let _ = stream.write_all(encode::serialize(&first_message).as_slice());
        info!("Sent version message");

        // Setup StreamReader
        let read_stream = stream.try_clone().unwrap();
        let mut stream_reader = BufReader::new(read_stream);

        loop {
            //TODO replace consensus_decode() with bitcoin::encoding::decode_from_read()
            //let reply = encoding::decode_from_read::<V1NetworkMessage, _>(&mut stream_reader).unwrap();
            let reply = RawNetworkMessage::consensus_decode(&mut stream_reader);

            if let Ok(r) = reply {
                let payload = r.payload();

                if !handshake_complete && !matches!(payload, NetworkMessage::Verack | NetworkMessage::Version(_))
                {
                    // TODO this should return an Error type
                    return Ok(());
                }

                match payload {
                    NetworkMessage::Block(block) => {
                        let header = block.header;
                        let block_hash = header.block_hash();
                        blockhash_queue.retain(|bh| *bh != block_hash);

                        let prev_blockhash = header.prev_blockhash;
                        if let Some(prev_height) = hash_tracker.get_hash_height(&prev_blockhash) {
                            let height = prev_height + 1;
                            info!(
                                "recieved hash from peer at height: {:?} with hash {:?}",
                                height, block_hash
                            );

                            hash_tracker.insert_and_store(block_hash, height);

                            // check the block for any matching keys
                            let outs: Vec<_> = script_grep(spend_script, block)
                                .iter()
                                .map(|(outpoint, output)| Outs { outpoint: *outpoint, output: output.clone() })
                                .collect();

                            // write any of the keys and value
                            outs_file.write_items(outs);

                            // check if any of the outpoints are spent
                            let stored_outs: Vec<_> = outs_file
                                .read()
                                .iter()
                                .map(|outs: &Outs| (outs.outpoint, outs.output.clone())).collect();
                            let spent_outs = outpoint_grep(stored_outs, block);

                            spent_file.append_entries(spent_outs);
                        } else {
                            debug!(
                                "ignoring block {} received out of order preceded by {}",
                                block_hash, prev_blockhash
                            );
                        }

                        if blockhash_queue.is_empty() {
                            debug!("done, ready for next block");
                            let locator: BlockLocator = BlockLocator::from(vec![block_hash]);
                            let msg = build_headers_request(locator);
                            let _ = stream.write_all(encode::serialize(&msg).as_slice());
                        }
                    }
                    NetworkMessage::Headers(headers) => {
                        info!("recieved a headers message");
                        debug!("headers recieved are: {:?}", headers);
                        if headers.is_empty() {
                            info!("No new headers from peer (all caught up).");
                        } else {
                            let hashes: Vec<BlockHash> =
                                headers.iter().map(|h| h.block_hash()).collect();
                            let inv_vec: Vec<Inventory> =
                                hashes.iter().map(|h| Inventory::Block(*h)).collect();

                            let get_data_msg = RawNetworkMessage::new(
                                bitcoin::Network::Signet.magic(),
                                NetworkMessage::GetData(inv_vec.clone()),
                            );

                            blockhash_queue = hashes;

                            let _ = stream.write_all(encode::serialize(&get_data_msg).as_slice());
                        }
                    }
                    NetworkMessage::Inv(inv_vec) => {
                        for inv in inv_vec {
                            match inv {
                                Inventory::Block(hash) => {
                                    let known_hash = hash_tracker.contains_hash(hash);
                                    if !known_hash {
                                        let inv_message = RawNetworkMessage::new(
                                            bitcoin::Network::Signet.magic(),
                                            NetworkMessage::GetData(inv_vec.clone()),
                                        );

                                        info!("requestng block from peer: {}", hash);
                                        let _ = stream
                                            .write_all(encode::serialize(&inv_message).as_slice());
                                    }
                                }
                                _ => debug!("unimplemented {:?}", inv),
                            }
                        }
                    }
                    NetworkMessage::Version(_) => {
                        recieved_version_msg = true;
                        info!("Received version message from peer: {:?}", r.payload());

                        let second_message = RawNetworkMessage::new(
                            bitcoin::Network::Signet.magic(),
                            NetworkMessage::Verack,
                        );

                        let _ = stream.write_all(encode::serialize(&second_message).as_slice());

                        info!("reply to version message with Verack");
                    }
                    NetworkMessage::Verack => {
                        if recieved_version_msg {
                            info!("peer sent Verack");

                            let (height, hash) = hash_tracker.get_tip();
                            info!("send block height {} {:?} to peer", height, hash);

                            let (height, _) = hash_tracker.get_tip();
                            let locator_hashes: BlockLocator = hash_tracker.build_locator(height);
                            let msg = build_headers_request(locator_hashes);

                            let _ = stream.write_all(encode::serialize(&msg).as_slice());

                            handshake_complete = true;
                        } else {
                            // TODO this should return an Error type
                            return Ok(());
                        }
                    }
                    NetworkMessage::Ping(nonce) => {
                        if handshake_complete {
                            trace!("Received Ping {:?}", nonce);
                            let pong = NetworkMessage::Pong(*nonce);
                            let reply = RawNetworkMessage::new(bitcoin::Network::Signet.magic(), pong);
                            let _ = stream.write_all(encode::serialize(&reply).as_slice());
                            trace!("Sent Pong {:?}", nonce);
                        } else {
                            // TODO this should return an Error type
                            return Ok(());
                        }
                    }
                    _ => {
                        debug!("unimplemented: {:?}", r.payload());
                    }
                }
            } else {
                decoding_fails += 1;
                error!("error decoding raw network message {:?} {} times", reply, decoding_fails);
                if decoding_fails > 100 {
                    error!("reached connection error limit, shutting down");
                    let _ = stream.shutdown(Shutdown::Both);

                    // TODO this should return an Error type
                    return Ok(());
                }
            }
        }
    } else {
        error!("Failed to open connection");
    }

    Ok(())
}

fn build_version_message(address: SocketAddr) -> NetworkMessage {
    // Building version message, see https://en.bitcoin.it/wiki/Protocol_documentation#version
    let my_address = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)), 0);

    // "bitfield of features to be enabled for this connection"
    let services = p2p::ServiceFlags::NONE;

    // "standard UNIX timestamp in seconds"
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).expect("Time error").as_secs();

    // "The network address of the node receiving this message"
    let addr_recv = address::Address::new(&address, p2p::ServiceFlags::NONE);

    // "The network address of the node emitting this message"
    let addr_from = address::Address::new(&my_address, p2p::ServiceFlags::NONE);

    // "Node random nonce, randomly generated every time a version packet is sent. This nonce is used to detect connections to self."
    let nonce: u64 = bitcoin::secp256k1::rand::thread_rng().gen();

    // "User Agent (0x00 if string is 0 bytes long)"
    let user_agent = String::from("rutabaga");

    // "The last block received by the emitting node"
    let start_height: i32 = 0;

    bitcoin::p2p::message::NetworkMessage::Version(message_network::VersionMessage {
        version: PROTOCOL_VERSION,
        services,
        timestamp: timestamp as i64,
        receiver: addr_recv,
        sender: addr_from,
        nonce,
        user_agent,
        start_height,
        relay: false,
    })
}

use std::path::PathBuf;
fn arg_parse(args: Vec<String>) -> Option<(SocketAddr, PathBuf, ScriptBuf, PathBuf, PathBuf)> {
    // prevent duplicates
    let mut paths = std::collections::HashSet::new();

    if args.len() < 5 {
        error!(
            "Usage: {} <node_ip_address> <path_to_data_dir> <keys_file> <outputs_file>",
            args[0]
        );
        process::exit(1);
    }

    let str_address = &args[1];
    let address = str_address.parse().unwrap_or_else(|error| {
        error!("Error parsing address: {:?}", error);
        process::exit(1);
    });

    let str_tracker_path = &args[2];
    paths.insert(str_tracker_path);
    let tracker_path = Path::new(&str_tracker_path).to_path_buf();

    let str_keys_path = &args[3];
    paths.insert(str_keys_path);
    let spend_script = read_pubkey_from_file(str_keys_path);

    let str_outputs_path = &args[4];
    paths.insert(str_outputs_path);
    let outputs_path = Path::new(&str_outputs_path).to_path_buf();

    let str_spent_path = &args[5];
    paths.insert(str_spent_path);
    let spent_path = Path::new(&str_spent_path).to_path_buf();

    if paths.len() < 4 {
        error!(
            "Error paths are not unique: {:?} {:?} {:?} {:?}",
            str_tracker_path, str_keys_path, str_outputs_path, str_spent_path
        );
        // TODO this should be an error type returned
        return None
    }

    Some((address, tracker_path, spend_script, outputs_path, spent_path))
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    env_logger::init();
    info!("Loading Rutabaga");

    let args: Vec<String> = env::args().collect();
    let (address, tracker_path, spend_script, outputs_path, spent_path) = arg_parse(args).unwrap();

    let _ =
        connect(Network::Signet, address, &spend_script, &outputs_path, &spent_path, &tracker_path)
            .await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use bitcoin::hashes::sha256d;
    use std::net::TcpListener;
    use std::thread;
    use tempfile::NamedTempFile;
    use bitcoin::block::Header;

    use bitcoin::blockdata::block::{Block, TxMerkleNode, Version};
    use bitcoin::pow::CompactTarget;

    const GENESIS_BLOCKHASH: &str = "00000008819873e925422c1ff0f99f7cc9bbb232af63a077a480a3633bee1ef6";

    fn files() -> (NamedTempFile, NamedTempFile, NamedTempFile) {
        let tracker_file = NamedTempFile::new().unwrap();
        let outs_file = NamedTempFile::new().unwrap();
        let spent_file = NamedTempFile::new().unwrap();

        (tracker_file, outs_file, spent_file)
    }

    fn hash(array: [u8; 32]) -> sha256d::Hash { sha256d::Hash::from_byte_array(array) }

    fn create_block_hash(height: u32) -> BlockHash {
        BlockHash::from_byte_array(hash([height as u8; 32]).to_byte_array())
    }

    pub fn get_transaction(file: &str) -> bitcoin::Transaction {
        let file = format!("tests/transaction_{file}.bin");
        let tx_data = fs::read(file).unwrap();
        Decodable::consensus_decode(&mut tx_data.as_slice()).unwrap()
    }

    #[tokio::test]
    async fn no_server_response() {
        let (tracker_file, outs_file, spent_file) = files();

        // Bind to port 0 for a random available port
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        // Spawn mock server and drop connection immediately
        thread::spawn(move || {
            if let Ok((mut _socket, _)) = listener.accept() {
            }
        });

        let spend_script = ScriptBuf::new();

        let result =
            connect(
                Network::Signet,
                addr,
                &spend_script,
                outs_file.path(),
                spent_file.path(),
                tracker_file.path()
            ).await;
        // TODO this should be an error type.
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn handshake_response() {
        let (tracker_file, outs_file, spent_file) = files();

        let (socket, handle) = phantom_node::handshake_handler();

        // Spawn mock server
        let spend_script = ScriptBuf::new();

        let _result =
            connect(
                Network::Signet,
                socket,
                &spend_script,
                outs_file.path(),
                spent_file.path(),
                tracker_file.path()
            ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn ignores_ping_before_handshake() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::ping_before_sending_version();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn ignores_verack_before_handshake() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::verack_before_sending_version();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn ignores_header_request_before_handshake() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::header_request_before_sending_version();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn ignores_block_request_before_handshake() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::block_message_before_sending_version();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn ignores_inv_request_before_handshake() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::inv_request_before_sending_version();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn start_ibd() {
        let (tracker_file, outs_file, spent_file) = files();
        let (socket, handle) = phantom_node::ibd_handler();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn resume_node() {
        let (tracker_file, outs_file, spent_file) = files();
        let mut tracker = HashTracker::new(tracker_file.path());

        let block_hash = create_block_hash(1);
        tracker.insert_and_store(block_hash, 1);

        let (socket, handle) = phantom_node::resume_handler();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());
    }

    #[tokio::test]
    async fn resume_node_from_orphan() {
        let (tracker_file, outs_file, spent_file) = files();
        let mut tracker = HashTracker::new(tracker_file.path());

        let block_hash = create_block_hash(0);
        tracker.insert_and_store(block_hash, 1);

        let (socket, handle) = phantom_node::resume_from_orphan_handler();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());

        let tracker = HashTracker::new(tracker_file.path());

        let non_orphan_hash = "240e8d0a18af05060f7a2ad6c70c4ac97f7b997a256a5949281d863963b7e4d7";
        let non_orphan_block_hash: BlockHash = non_orphan_hash.parse().unwrap();
        assert_eq!(tracker.get_hash_by_height(1).unwrap(), non_orphan_block_hash);
    }

    #[tokio::test]
    async fn resume_node_from_multiple_orphan_blocks() {
        let (tracker_file, outs_file, spent_file) = files();
        let mut tracker = HashTracker::new(tracker_file.path());

        let mut block_hash = create_block_hash(0);
        tracker.insert_and_store(block_hash, 1);

        block_hash = create_block_hash(1);
        tracker.insert_and_store(block_hash, 2);

        let (socket, handle) = phantom_node::resume_from_multiple_orphan_handler();

        let spend_script = ScriptBuf::new();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());

        let tracker = HashTracker::new(tracker_file.path());

        let non_orphan_hash = "240e8d0a18af05060f7a2ad6c70c4ac97f7b997a256a5949281d863963b7e4d7";
        let non_orphan_block_hash: BlockHash = non_orphan_hash.parse().unwrap();
        assert_eq!(tracker.get_hash_by_height(1).unwrap(), non_orphan_block_hash);
    }

    fn create_secound_block(txdata: Vec<bitcoin::Transaction>) -> Block {
        // the first header - note that the genesis block hash is the prev_blockhash.
        let genesis_block_hash: BlockHash = GENESIS_BLOCKHASH.parse().unwrap();
        let first_header = Header {
            version: Version::TWO,
            prev_blockhash: genesis_block_hash,
            merkle_root: TxMerkleNode::all_zeros(),
            time: 0,
            bits: CompactTarget::default(),
            nonce: 0,
        };

        bitcoin::Block {
            header: first_header,
            txdata
        }
    }

    #[tokio::test]
    async fn parse_block_outs() {
        let (tracker_file, outs_file, spent_file) = files();

        let tx_2462 = get_transaction("2462");
        let tx_8926 = get_transaction("8926");

        // the first tx is skipped as coin-base.
        let txdata = vec![tx_2462, tx_8926.clone()];
        let block = vec![create_secound_block(txdata)];

        let (socket, handle) = phantom_node::defined_block_handler(block);

        // set ownership of wallet to be the owner of the second output.
        let spend_script = tx_8926.output[1].script_pubkey.clone();

        let _result = connect(
            Network::Signet,
            socket,
            &spend_script,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());

        let mut outs = EncodingFile::new(outs_file.path()); 
        assert!(outs.len::<Outs>() == 1);

        let Outs { outpoint: _, ref output } = outs.read()[0];
        assert_eq!(output.value.to_sat(), 1_000);
    }

    #[tokio::test]
    async fn parse_block_spends() {
        let (tracker_file, outs_file, spent_file) = files();

        let tx_2462 = get_transaction("2462");
        let tx_8926 = get_transaction("8926");

        let pubkey = tx_8926.output[1].script_pubkey.clone();

        let previous_output = OutPoint {
            txid: tx_8926.compute_txid(),
            vout: 1,
        };

        let tx_in = bitcoin::TxIn {
            previous_output,
            script_sig: pubkey.clone(),
            sequence: bitcoin::Sequence::ENABLE_RBF_NO_LOCKTIME,
            witness: bitcoin::Witness::default(),
        };

        let spend_tx = bitcoin::Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![tx_in],
            output: vec![]
        };

        // the first tx is skipped as coin-base.
        let txdata = vec![tx_2462.clone(), tx_8926.clone()];
        let secound_block = create_secound_block(txdata.clone());

        let next_header = Header {
            version: Version::TWO,
            prev_blockhash: secound_block.block_hash(),
            merkle_root: TxMerkleNode::all_zeros(),
            time: 0,
            bits: CompactTarget::default(),
            nonce: 0,
        };

        let next_block = bitcoin::Block {
            header: next_header,
            txdata: vec![tx_2462.clone(), spend_tx]
        };
        
        let blocks = vec![secound_block, next_block];

        let (socket, handle) = phantom_node::defined_block_handler(blocks);

        let _result = connect(
            Network::Signet,
            socket,
            &pubkey,
            outs_file.path(),
            spent_file.path(),
            tracker_file.path()
        ).await;

        assert!(handle.join().is_ok());

        let mut outs = EncodingFile::new(outs_file.path()); 
        assert!(outs.len::<Outs>() == 1);
        let Outs { outpoint: _, ref output } = outs.read()[0];
        assert_eq!(output.value.to_sat(), 1_000);

        let mut spent = SpentFile::new(spent_file.path()); 
        assert!(spent.len() == 1);
        let outpoint = spent.read()[0];
        assert_eq!(outpoint.vout, 1);
        assert_eq!(outpoint.txid, tx_8926.compute_txid());
    }
}
