//! Kanata's names for the keys a keyboard has, keyed by Linux evdev code (the KEY_* numbers of
//! linux/input-event-codes.h). See ADR 0005 for how a name is chosen and why the table is checked in.

/// Evdev code and the canonical kanata name, sorted by code. It covers the keys the built-in layouts
/// use, and the media, system and F13 to F24 keys a key can send ([`crate::key_picker`]); a new layout (JIS needs `KEY_YEN`, 124) adds its entries. The test below parses
/// `third_party/kanata/parser/src/keys/mod.rs` and fails when an entry disagrees with it.
const TABLE: &[(u16, &str)] = &[
    (1, "esc"),      // KEY_ESC
    (2, "1"),        // KEY_1
    (3, "2"),        // KEY_2
    (4, "3"),        // KEY_3
    (5, "4"),        // KEY_4
    (6, "5"),        // KEY_5
    (7, "6"),        // KEY_6
    (8, "7"),        // KEY_7
    (9, "8"),        // KEY_8
    (10, "9"),       // KEY_9
    (11, "0"),       // KEY_0
    (12, "min"),     // KEY_MINUS
    (13, "eql"),     // KEY_EQUAL
    (14, "bspc"),    // KEY_BACKSPACE
    (15, "tab"),     // KEY_TAB
    (16, "q"),       // KEY_Q
    (17, "w"),       // KEY_W
    (18, "e"),       // KEY_E
    (19, "r"),       // KEY_R
    (20, "t"),       // KEY_T
    (21, "y"),       // KEY_Y
    (22, "u"),       // KEY_U
    (23, "i"),       // KEY_I
    (24, "o"),       // KEY_O
    (25, "p"),       // KEY_P
    (26, "lbrc"),    // KEY_LEFTBRACE
    (27, "rbrc"),    // KEY_RIGHTBRACE
    (28, "ret"),     // KEY_ENTER
    (29, "lctrl"),   // KEY_LEFTCTRL
    (30, "a"),       // KEY_A
    (31, "s"),       // KEY_S
    (32, "d"),       // KEY_D
    (33, "f"),       // KEY_F
    (34, "g"),       // KEY_G
    (35, "h"),       // KEY_H
    (36, "j"),       // KEY_J
    (37, "k"),       // KEY_K
    (38, "l"),       // KEY_L
    (39, "scln"),    // KEY_SEMICOLON
    (40, "apo"),     // KEY_APOSTROPHE
    (41, "grv"),     // KEY_GRAVE
    (42, "lshift"),  // KEY_LEFTSHIFT
    (43, "bksl"),    // KEY_BACKSLASH
    (44, "z"),       // KEY_Z
    (45, "x"),       // KEY_X
    (46, "c"),       // KEY_C
    (47, "v"),       // KEY_V
    (48, "b"),       // KEY_B
    (49, "n"),       // KEY_N
    (50, "m"),       // KEY_M
    (51, "comm"),    // KEY_COMMA
    (52, "."),       // KEY_DOT
    (53, "/"),       // KEY_SLASH
    (54, "rshift"),  // KEY_RIGHTSHIFT
    (55, "kp*"),     // KEY_KPASTERISK
    (56, "lalt"),    // KEY_LEFTALT
    (57, "spc"),     // KEY_SPACE
    (58, "caps"),    // KEY_CAPSLOCK
    (59, "f1"),      // KEY_F1
    (60, "f2"),      // KEY_F2
    (61, "f3"),      // KEY_F3
    (62, "f4"),      // KEY_F4
    (63, "f5"),      // KEY_F5
    (64, "f6"),      // KEY_F6
    (65, "f7"),      // KEY_F7
    (66, "f8"),      // KEY_F8
    (67, "f9"),      // KEY_F9
    (68, "f10"),     // KEY_F10
    (69, "nlck"),    // KEY_NUMLOCK
    (70, "scrlck"),  // KEY_SCROLLLOCK
    (71, "kp7"),     // KEY_KP7
    (72, "kp8"),     // KEY_KP8
    (73, "kp9"),     // KEY_KP9
    (74, "kp-"),     // KEY_KPMINUS
    (75, "kp4"),     // KEY_KP4
    (76, "kp5"),     // KEY_KP5
    (77, "kp6"),     // KEY_KP6
    (78, "kp+"),     // KEY_KPPLUS
    (79, "kp1"),     // KEY_KP1
    (80, "kp2"),     // KEY_KP2
    (81, "kp3"),     // KEY_KP3
    (82, "kp0"),     // KEY_KP0
    (83, "kp."),     // KEY_KPDOT
    (86, "102d"),    // KEY_102ND
    (87, "f11"),     // KEY_F11
    (88, "f12"),     // KEY_F12
    (89, "ro"),      // KEY_RO
    (96, "kprt"),    // KEY_KPENTER
    (97, "rctrl"),   // KEY_RIGHTCTRL
    (98, "kp/"),     // KEY_KPSLASH
    (99, "ssrq"),    // KEY_SYSRQ
    (100, "ralt"),   // KEY_RIGHTALT
    (102, "home"),   // KEY_HOME
    (103, "up"),     // KEY_UP
    (104, "pgup"),   // KEY_PAGEUP
    (105, "lft"),    // KEY_LEFT
    (106, "rght"),   // KEY_RIGHT
    (107, "end"),    // KEY_END
    (108, "down"),   // KEY_DOWN
    (109, "pgdn"),   // KEY_PAGEDOWN
    (110, "ins"),    // KEY_INSERT
    (111, "del"),    // KEY_DELETE
    (113, "mute"),   // KEY_MUTE
    (114, "voldwn"), // KEY_VOLUMEDOWN
    (115, "volu"),   // KEY_VOLUMEUP
    (116, "powr"),   // KEY_POWER
    (119, "pause"),  // KEY_PAUSE
    (121, "kp,"),    // KEY_KPCOMMA
    (125, "lmeta"),  // KEY_LEFTMETA
    (126, "rmeta"),  // KEY_RIGHTMETA
    (127, "menu"),   // KEY_COMPOSE, see EXCEPTIONS
    (140, "calc"),   // KEY_CALC
    (142, "zzz"),    // KEY_SLEEP
    (143, "wkup"),   // KEY_WAKEUP
    (155, "mail"),   // KEY_MAIL
    (158, "bck"),    // KEY_BACK
    (159, "fwd"),    // KEY_FORWARD
    (161, "eject"),  // KEY_EJECTCD
    (163, "next"),   // KEY_NEXTSONG
    (164, "pp"),     // KEY_PLAYPAUSE
    (165, "prev"),   // KEY_PREVIOUSSONG
    (172, "hmpg"),   // KEY_HOMEPAGE
    (183, "f13"),    // KEY_F13
    (184, "f14"),    // KEY_F14
    (185, "f15"),    // KEY_F15
    (186, "f16"),    // KEY_F16
    (187, "f17"),    // KEY_F17
    (188, "f18"),    // KEY_F18
    (189, "f19"),    // KEY_F19
    (190, "f20"),    // KEY_F20
    (191, "f21"),    // KEY_F21
    (192, "f22"),    // KEY_F22
    (193, "f23"),    // KEY_F23
    (194, "f24"),    // KEY_F24
    (224, "brdown"), // KEY_BRIGHTNESSDOWN
    (225, "brup"),   // KEY_BRIGHTNESSUP
    (226, "mdia"),   // KEY_MEDIA
    (229, "bldn"),   // KEY_KBDILLUMDOWN
    (230, "blup"),   // KEY_KBDILLUMUP
];

/// Codes whose table name is not the canonical one ADR 0005 describes (the first ASCII name without a
/// capital). `comp` is that name for `KEY_COMPOSE`, but kanata warns that it is not a compose key and
/// asks for `menu`, which resolves to the same key; a generated file must not warn.
pub const EXCEPTIONS: &[u16] = &[127];

/// Every evdev code the table names, in order.
pub fn codes() -> impl Iterator<Item = u16> {
    TABLE.iter().map(|&(code, _)| code)
}

/// The kanata name of the key with this evdev code, or `None` when the table does not hold it.
#[must_use]
pub fn kanata_name(code: u16) -> Option<&'static str> {
    TABLE
        .binary_search_by_key(&code, |&(c, _)| c)
        .ok()
        .map(|i| TABLE[i].1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    /// What upstream's key parser says, read from the pinned submodule's source.
    struct Upstream {
        /// `OsCode` variant name to evdev code, from the enum of that name.
        codes: HashMap<String, u16>,
        /// Every name the `str_to_oscode` match accepts on Linux, in upstream's order, with its variant.
        arms: Vec<(String, String)>,
        /// The default mappings, which `str_to_oscode` looks up before the match.
        defaults: Vec<(String, String)>,
    }

    fn quoted(s: &str) -> Vec<String> {
        s.split('"').skip(1).step_by(2).map(str::to_owned).collect()
    }

    fn variant(s: &str) -> Option<String> {
        let rest = s.split("OsCode::").nth(1)?;
        Some(
            rest.chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect(),
        )
    }

    fn upstream() -> Upstream {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../third_party/kanata/parser/src/keys/mod.rs");
        let src = fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!(
                "{}: {e} (run: git submodule update --init third_party/kanata)",
                path.display()
            )
        });
        let lines: Vec<&str> = src.lines().map(str::trim).collect();

        let start = lines
            .iter()
            .position(|l| l.starts_with("pub enum OsCode"))
            .unwrap();
        let mut codes = HashMap::new();
        for l in &lines[start + 1..] {
            if *l == "}" {
                break;
            }
            if let Some((name, n)) = l.trim_end_matches(',').split_once(" = ")
                && let Ok(n) = n.parse()
            {
                codes.insert(name.to_owned(), n);
            }
        }

        let from = lines
            .iter()
            .position(|l| l.starts_with("pub fn str_to_oscode"))
            .unwrap();
        let to = lines
            .iter()
            .position(|l| l.contains("_ => return None"))
            .unwrap();
        let mut arms = Vec::new();
        let mut cfg: Option<&str> = None;
        for l in &lines[from..to] {
            if l.starts_with("#[cfg") {
                // why: the check below only looks for "linux" in the attribute, which is wrong for
                // not(target_os = "linux"); stop rather than read such an arm the wrong way.
                assert!(
                    !l.contains("not("),
                    "upstream uses {l}: teach this parser about not()"
                );
                cfg = Some(l);
            } else if let Some((left, right)) = l.split_once("=>") {
                let on_linux = cfg.take().is_none_or(|c| c.contains("\"linux\""));
                if l.starts_with('"')
                    && on_linux
                    && let Some(v) = variant(right)
                {
                    arms.extend(quoted(left).into_iter().map(|n| (n, v.clone())));
                }
            } else if !l.is_empty() && !l.starts_with("//") {
                cfg = None;
            }
        }

        let at = lines
            .iter()
            .position(|l| l.contains("const DEFAULT_MAPPINGS"))
            .unwrap();
        let mut defaults = Vec::new();
        for l in &lines[at + 1..] {
            if l.starts_with("];") {
                break;
            }
            if let Some(rest) = l.strip_prefix("(\"")
                && let Some(v) = variant(l)
            {
                let name = rest.split("\", ").next().unwrap().replace("\\\\", "\\");
                defaults.push((name, v));
            }
        }
        Upstream {
            codes,
            arms,
            defaults,
        }
    }

    impl Upstream {
        /// Names in the order the ADR's rule reads them: the match arms, then the defaults.
        fn aliases(&self) -> impl Iterator<Item = &(String, String)> {
            self.arms.iter().chain(&self.defaults)
        }

        /// What `str_to_oscode` returns for a name: the defaults win, then the first arm.
        fn resolve(&self, name: &str) -> Option<u16> {
            let (_, v) = self
                .defaults
                .iter()
                .chain(&self.arms)
                .find(|(n, _)| n == name)?;
            self.codes.get(v).copied()
        }
    }

    /// The rule ADR 0005 states: the first name, in upstream's order, that is ASCII and has no
    /// capital letter.
    fn canonical(up: &Upstream, variant: &str) -> Option<String> {
        up.aliases()
            .filter(|(_, v)| v == variant)
            .map(|(n, _)| n)
            .find(|n| n.is_ascii() && !n.chars().any(|c| c.is_ascii_uppercase()))
            .cloned()
    }

    #[test]
    fn table_is_sorted_and_unique() {
        assert!(TABLE.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn table_agrees_with_pinned_kanata() {
        let up = upstream();
        for &(code, name) in TABLE {
            let variants: Vec<&String> = up
                .codes
                .iter()
                .filter(|&(_, &c)| c == code)
                .map(|(v, _)| v)
                .collect();
            assert!(
                !variants.is_empty(),
                "evdev code {code} is not an upstream key any more"
            );
            assert!(
                EXCEPTIONS.contains(&code)
                    || variants
                        .iter()
                        .any(|v| canonical(&up, v).as_deref() == Some(name)),
                "evdev code {code}: the table says {name:?}, upstream says {:?}",
                variants
                    .iter()
                    .map(|v| canonical(&up, v))
                    .collect::<Vec<_>>()
            );
            // The name must still parse to this key: the defaults win, then the first match.
            assert_eq!(
                up.resolve(name),
                Some(code),
                "upstream resolves {name:?} elsewhere"
            );
        }
    }

    #[test]
    fn covers_the_iso_and_abnt2_keys() {
        assert_eq!(kanata_name(86), Some("102d")); // KEY_102ND
        assert_eq!(kanata_name(89), Some("ro")); // KEY_RO
        assert_eq!(kanata_name(121), Some("kp,")); // KEY_KPCOMMA
        assert_eq!(kanata_name(0), None);
    }
}
