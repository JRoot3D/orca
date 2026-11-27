use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};

/// Terminal color scheme; `ansi` holds the 16 base colors.
#[derive(Debug, Clone)]
pub struct TerminalPalette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub ansi: [Rgb; 16],
}

const fn rgb(hex: u32) -> Rgb {
    Rgb { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
}

impl TerminalPalette {
    /// Approximates the Electron app's default "Ghostty Default Style Dark" terminal theme.
    pub fn dark() -> Self {
        Self {
            foreground: rgb(0xffffff),
            background: rgb(0x0a0a0a),
            cursor: rgb(0xffffff),
            selection: rgb(0x3a3d41),
            ansi: [
                rgb(0x1d1f21), rgb(0xcc6666), rgb(0xb5bd68), rgb(0xf0c674),
                rgb(0x81a2be), rgb(0xb294bb), rgb(0x8abeb7), rgb(0xc5c8c6),
                rgb(0x666666), rgb(0xd54e53), rgb(0xb9ca4a), rgb(0xe7c547),
                rgb(0x7aa6da), rgb(0xc397d8), rgb(0x70c0b1), rgb(0xeaeaea),
            ],
        }
    }

    /// Approximates "Builtin Tango Light".
    pub fn light() -> Self {
        Self {
            foreground: rgb(0x000000),
            background: rgb(0xffffff),
            cursor: rgb(0x000000),
            selection: rgb(0xb5d5ff),
            ansi: [
                rgb(0x000000), rgb(0xcc0000), rgb(0x4e9a06), rgb(0xc4a000),
                rgb(0x3465a4), rgb(0x75507b), rgb(0x06989a), rgb(0xd3d7cf),
                rgb(0x555753), rgb(0xef2929), rgb(0x8ae234), rgb(0xfce94f),
                rgb(0x729fcf), rgb(0xad7fa8), rgb(0x34e2e2), rgb(0xeeeeec),
            ],
        }
    }

    pub fn resolve(&self, color: Color, overrides: &alacritty_terminal::term::color::Colors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Indexed(i) => overrides[i as usize].unwrap_or_else(|| self.indexed(i)),
            Color::Named(named) => overrides[named].unwrap_or_else(|| self.named(named)),
        }
    }

    fn named(&self, named: NamedColor) -> Rgb {
        let idx = named as usize;
        match named {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.foreground),
            _ if idx < 16 => self.ansi[idx],
            // Dim variants (DimBlack..DimWhite) follow the 16 base colors.
            _ if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&idx) => {
                dim(self.ansi[idx - NamedColor::DimBlack as usize])
            }
            _ => self.foreground,
        }
    }

    pub fn indexed(&self, i: u8) -> Rgb {
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let i = i - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                Rgb { r: level(i / 36), g: level((i / 6) % 6), b: level(i % 6) }
            }
            _ => {
                let v = 8 + (i - 232) * 10;
                Rgb { r: v, g: v, b: v }
            }
        }
    }
}

fn dim(c: Rgb) -> Rgb {
    Rgb { r: (c.r as u16 * 2 / 3) as u8, g: (c.g as u16 * 2 / 3) as u8, b: (c.b as u16 * 2 / 3) as u8 }
}
