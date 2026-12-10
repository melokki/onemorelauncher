//! Shared local IPC, with no GUI or desktop dependencies.
pub mod ipc;
pub mod desktop;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Command {
    Open = 1,
    Close = 2,
    Toggle = 3,
    Dark = 4,
    Light = 5,
    Quit = 6,
    Start = 7,
    Status = 8,
    ResetHistory = 9,
    ReloadConfig = 10,
    ShowSettings = 11,
    ShowMarketplace = 12,
    ApplyPreferences = 13,
    ClearUsageHistory = 14,
    ShowAbout = 15,
}

impl Command {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "open" => Some(Self::Open),
            "close" => Some(Self::Close),
            "toggle" => Some(Self::Toggle),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "quit" => Some(Self::Quit),
            "start" => Some(Self::Start),
            "status" => Some(Self::Status),
            "reset-history" => Some(Self::ResetHistory),
            "reload-config" => Some(Self::ReloadConfig),
            _ => None,
        }
    }

    pub fn can_start(self) -> bool {
        matches!(self, Self::Open | Self::Toggle | Self::Start)
    }

    pub(crate) fn from_wire(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Open),
            2 => Some(Self::Close),
            3 => Some(Self::Toggle),
            4 => Some(Self::Dark),
            5 => Some(Self::Light),
            6 => Some(Self::Quit),
            7 => Some(Self::Start),
            8 => Some(Self::Status),
            9 => Some(Self::ResetHistory),
            10 => Some(Self::ReloadConfig),
            11 => Some(Self::ShowSettings),
            12 => Some(Self::ShowMarketplace),
            13 => Some(Self::ApplyPreferences),
            14 => Some(Self::ClearUsageHistory),
            15 => Some(Self::ShowAbout),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manager_commands_have_distinct_wire_opcodes() {
        assert_eq!(Command::from_wire(11), Some(Command::ShowSettings));
        assert_eq!(Command::from_wire(12), Some(Command::ShowMarketplace));
        assert!(!Command::ShowSettings.can_start());
        assert!(!Command::ShowMarketplace.can_start());
        assert_eq!(Command::from_wire(13), Some(Command::ApplyPreferences));
        assert_eq!(Command::from_wire(14), Some(Command::ClearUsageHistory));
        assert_eq!(Command::from_wire(15), Some(Command::ShowAbout));
        assert!(!Command::ShowAbout.can_start());
        assert!(!Command::ApplyPreferences.can_start());
        assert!(!Command::ClearUsageHistory.can_start());
    }

    #[test]
    fn commands_round_trip() {
        for name in ["open", "close", "toggle", "dark", "light", "quit", "start", "status", "reset-history", "reload-config"] {
            let command = Command::parse(name).unwrap();
            assert_eq!(Command::from_wire(command as u8), Some(command));
        }
        assert_eq!(Command::parse("open arbitrary command"), None);
        assert_eq!(Command::from_wire(0), None);
        assert_eq!(Command::from_wire(255), None);
        assert!(!Command::Quit.can_start());
        assert!(!Command::ResetHistory.can_start());
        assert!(Command::Toggle.can_start());
    }
}
