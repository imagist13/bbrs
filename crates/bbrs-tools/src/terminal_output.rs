#[derive(Default)]
pub(crate) struct TerminalOutputFilter {
    line: Vec<u8>,
    pending_cr: bool,
    escape: EscapeState,
    csi_params: Vec<u8>,
}

#[derive(Default)]
enum EscapeState {
    #[default]
    None,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

impl TerminalOutputFilter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn feed(&mut self, bytes: &[u8]) -> String {
        let mut output = Vec::new();
        for &byte in bytes {
            if self.consume_escape(byte) {
                continue;
            }

            if self.pending_cr {
                self.pending_cr = false;
                if byte == b'\n' {
                    self.flush_line(&mut output);
                    continue;
                }
                self.line.clear();
            }

            match byte {
                b'\r' => self.pending_cr = true,
                b'\n' => self.flush_line(&mut output),
                b'\t' => self.line.push(b'\t'),
                0x08 => {
                    self.line.pop();
                }
                0x1b => self.escape = EscapeState::Esc,
                0x00..=0x1f | 0x7f => {}
                _ => self.line.push(byte),
            }
        }
        String::from_utf8_lossy(&output).into_owned()
    }

    pub(crate) fn finish(&mut self) -> String {
        self.pending_cr = false;
        self.escape = EscapeState::None;
        let mut output = Vec::new();
        if !self.line.is_empty() {
            output.extend_from_slice(&self.line);
            self.line.clear();
        }
        String::from_utf8_lossy(&output).into_owned()
    }

    fn flush_line(&mut self, output: &mut Vec<u8>) {
        output.extend_from_slice(&self.line);
        output.push(b'\n');
        self.line.clear();
    }

    fn consume_escape(&mut self, byte: u8) -> bool {
        match self.escape {
            EscapeState::None => false,
            EscapeState::Esc => {
                self.escape = match byte {
                    b'[' => {
                        self.csi_params.clear();
                        EscapeState::Csi
                    }
                    b']' => EscapeState::Osc,
                    _ => EscapeState::None,
                };
                true
            }
            EscapeState::Csi => {
                if (0x40..=0x7e).contains(&byte) {
                    self.apply_csi(byte);
                    self.escape = EscapeState::None;
                } else if (0x20..=0x3f).contains(&byte) {
                    self.csi_params.push(byte);
                }
                true
            }
            EscapeState::Osc => {
                if byte == 0x07 {
                    self.escape = EscapeState::None;
                } else if byte == 0x1b {
                    self.escape = EscapeState::OscEsc;
                }
                true
            }
            EscapeState::OscEsc => {
                self.escape = if byte == b'\\' {
                    EscapeState::None
                } else if byte == 0x1b {
                    EscapeState::OscEsc
                } else {
                    EscapeState::Osc
                };
                true
            }
        }
    }

    fn apply_csi(&mut self, command: u8) {
        match command {
            // Progress renderers commonly move the cursor to a column or ask
            // to erase output before drawing the next frame on the same line.
            b'G' | b'H' | b'f' | b'J' | b'K' => {
                self.line.clear();
                self.pending_cr = false;
            }
            _ => {}
        }
    }
}

pub(crate) fn sanitize_terminal_bytes(bytes: &[u8]) -> String {
    let mut filter = TerminalOutputFilter::new();
    let mut output = filter.feed(bytes);
    output.push_str(&filter.finish());
    output
}

#[cfg(test)]
#[path = "terminal_output_test.rs"]
mod terminal_output_test;
