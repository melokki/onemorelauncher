//! Platform boundary: temporary development console until native activation/IPC.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Close,
    Toggle,
    Dark,
    Light,
    Quit,
    Help,
}

impl Command {
    pub const HELP: &'static str = "Console: open | close | toggle | dark | light | quit | help";

    pub fn parse(line: &str) -> Option<Self> {
        match line.trim() {
            "open" => Some(Self::Open),
            "close" => Some(Self::Close),
            "toggle" => Some(Self::Toggle),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            "quit" => Some(Self::Quit),
            "help" => Some(Self::Help),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_commands_only() {
        assert_eq!(Command::parse(" toggle\n"), Some(Command::Toggle));
        assert_eq!(Command::parse("dark"), Some(Command::Dark));
        assert_eq!(Command::parse("light"), Some(Command::Light));
        assert_eq!(Command::parse("quit"), Some(Command::Quit));
        assert_eq!(Command::parse(""), None);
        assert_eq!(Command::parse("open arbitrary command"), None);
    }
}
