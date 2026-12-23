//! Windows command-line encoding for programs using Microsoft CRT argv rules.
//!
//! Not suitable for cmd.exe, batch files, or programs with custom argument
//! parsing. The executable must also be passed separately as lpApplicationName.
//! This module does not launch processes or provide an environment.

const MAX_COMMAND_LINE: usize = 32_767;
const QUOTE: u16 = b'"' as u16;
const SLASH: u16 = b'\\' as u16;

pub(crate) fn encode(executable: &[u16], arguments: &[&[u16]]) -> Result<Vec<u16>, &'static str> {
    // argv[0] has special parsing rules and is not escaped like later args.
    if executable.is_empty() || executable.iter().any(|&c| c == 0 || c == QUOTE) {
        return Err("invalid executable name");
    }
    if executable.len() > MAX_COMMAND_LINE - 3 {
        return Err("command line too long");
    }
    if arguments.iter().any(|arg| arg.contains(&0)) {
        return Err("argument contains NUL");
    }
    let mut line = Vec::new();
    line.push(QUOTE);
    line.extend_from_slice(executable);
    line.push(QUOTE);
    for arg in arguments {
        if line.len() > MAX_COMMAND_LINE - 4 {
            return Err("command line too long");
        }
        line.push(b' ' as u16);
        line.push(QUOTE);
        let mut slashes = 0usize;
        for &unit in *arg {
            if unit == SLASH {
                slashes += 1;
            } else {
                let escaped_slashes = if unit == QUOTE {
                    slashes * 2 + 1
                } else {
                    slashes
                };
                if escaped_slashes >= MAX_COMMAND_LINE - line.len() {
                    return Err("command line too long");
                }
                line.extend(std::iter::repeat(SLASH).take(escaped_slashes));
                line.push(unit);
                slashes = 0;
            }
            if line.len().saturating_add(slashes) >= MAX_COMMAND_LINE {
                return Err("command line too long");
            }
        }
        if slashes > (MAX_COMMAND_LINE - line.len()) / 2 {
            return Err("command line too long");
        }
        line.extend(std::iter::repeat(SLASH).take(slashes * 2));
        line.push(QUOTE);
        if line.len() >= MAX_COMMAND_LINE {
            return Err("command line too long");
        }
    }
    line.push(0);
    if line.len() > MAX_COMMAND_LINE {
        return Err("command line too long");
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().collect()
    }

    fn rendered(program: &str, args: &[&str]) -> String {
        let args: Vec<_> = args.iter().map(|arg| wide(arg)).collect();
        let slices: Vec<_> = args.iter().map(Vec::as_slice).collect();
        let encoded = encode(&wide(program), &slices).unwrap();
        assert_eq!(encoded.last(), Some(&0));
        String::from_utf16(&encoded[..encoded.len() - 1]).unwrap()
    }

    #[test]
    fn encodes_spaces_empty_quotes_and_backslashes() {
        assert_eq!(
            rendered(r"C:\Program Files\app.exe", &["", "a b", "a\"b"]),
            "\"C:\\Program Files\\app.exe\" \"\" \"a b\" \"a\\\"b\""
        );
        assert_eq!(
            rendered(r"C:\app.exe", &["x\\", "a\\\"b", "x\\y"]),
            "\"C:\\app.exe\" \"x\\\\\" \"a\\\\\\\"b\" \"x\\y\""
        );
    }

    #[test]
    fn rejects_nul_quotes_in_program_and_oversized_command_lines() {
        assert!(encode(&[], &[]).is_err());
        assert!(encode(&wide("bad\"name"), &[]).is_err());
        assert!(encode(&wide("app"), &[&[b'a' as u16, 0]]).is_err());
        let max = vec![b'x' as u16; MAX_COMMAND_LINE - 3];
        assert_eq!(encode(&max, &[]).unwrap().len(), MAX_COMMAND_LINE);
        assert!(encode(&vec![b'x' as u16; MAX_COMMAND_LINE - 2], &[]).is_err());
    }

    #[test]
    fn preserves_unpaired_utf16_without_loss() {
        let encoded = encode(&[b'a' as u16], &[&[0xd800]]).unwrap();
        assert!(encoded.contains(&0xd800));
    }

    #[test]
    fn arguments_respect_exact_command_line_length_limit() {
        let program = wide("a");
        // Program, space, argument quotes, and NUL consume seven units.
        let arg = vec![b'x' as u16; MAX_COMMAND_LINE - 7];
        assert_eq!(encode(&program, &[&arg]).unwrap().len(), MAX_COMMAND_LINE);
        let oversized = vec![b'x' as u16; MAX_COMMAND_LINE - 6];
        assert!(encode(&program, &[&oversized]).is_err());

        let prefix = vec![b'x' as u16; MAX_COMMAND_LINE - 9];
        let mut trailing_slash = prefix.clone();
        trailing_slash.push(SLASH);
        assert_eq!(
            encode(&program, &[&trailing_slash]).unwrap().len(),
            MAX_COMMAND_LINE
        );
        trailing_slash.push(SLASH);
        assert!(encode(&program, &[&trailing_slash]).is_err());

        let mut escaped_quote = prefix;
        escaped_quote.push(QUOTE);
        assert_eq!(
            encode(&program, &[&escaped_quote]).unwrap().len(),
            MAX_COMMAND_LINE
        );
        escaped_quote.push(QUOTE);
        assert!(encode(&program, &[&escaped_quote]).is_err());
    }
}
