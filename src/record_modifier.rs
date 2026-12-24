//! # RecordModifier
//!
//! A RecordModifier is a flag written alongside an entry to indicate how the
//! entry is handled.  Since a blockchain can have orphan blocks, it's
//! Sometimes required to "undo" an entry.  In which case, the modifier for
//! the entry written is Remove.  Most of the time however, when a piece of
//! data is encountered that is to be written, the Add modifier is used.

pub enum Modifier {
    Add,
    Remove
}

impl From<Modifier> for bool {
    fn from(toggle: Modifier) -> Self {
        match toggle {
            Modifier::Add => true,
            Modifier::Remove => false,
        }
    }
}

impl From<Modifier> for &[u8] {
    fn from(toggle: Modifier) -> Self {
        match toggle {
            Modifier::Add => &[1],
            Modifier::Remove => &[0],
        }
    }
}

impl From<Modifier> for u8 {
    fn from(toggle: Modifier) -> Self {
        let include:bool = matches!(toggle, Modifier::Add);
        include.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add() {
        let modifier: bool = Modifier::Add.into();
        assert!(modifier);
    }

    #[test]
    fn remove() {
        let modifier: bool = Modifier::Remove.into();
        assert!(!modifier);
    }

    #[test]
    fn to_byte() {
        let modifier: u8 = Modifier::Add.into();
        assert_eq!(modifier, 1);

        let modifier: u8 = Modifier::Remove.into();
        assert_eq!(modifier, 0);
    }

    #[test]
    fn to_slice() {
        let slice: &[u8] = Modifier::Add.into();
        assert_eq!(slice, &[1]);

        let slice: &[u8] = Modifier::Remove.into();
        assert_eq!(slice, &[0]);
    }
}
