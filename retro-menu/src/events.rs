use std::str::FromStr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEvent {
    Select { screen: u32, item: u32 },
    Back { screen: u32 },
    Cycle { screen: u32, item: u32, dir: i8 },
    Char { screen: u32, c: u32 },
    Move { screen: u32, to: u32 },
    Port { key: String, value: String },
    /// 0.2: what the game's decision input got, from this step on, for `polls` consecutive polls (polls >= 1). A poll no
    /// Feed run covers was NOT REPLACED (the game read its raw input there): a gap, never the same as `value 0`. Text:
    /// `<step> feed <value hex> <polls>`.
    Feed { value: u32, polls: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamped {
    pub step: u64,
    pub ev: MenuEvent,
}

pub fn write_events(evs: &[Stamped]) -> String {
    let mut result = String::new();
    for stamped in evs {
        match &stamped.ev {
            MenuEvent::Select { screen, item } => {
                result.push_str(&format!("{} select {} {}\n", stamped.step, screen, item));
            }
            MenuEvent::Back { screen } => {
                result.push_str(&format!("{} back {}\n", stamped.step, screen));
            }
            MenuEvent::Cycle { screen, item, dir } => {
                result.push_str(&format!("{} cycle {} {} {:+}\n", stamped.step, screen, item, dir));
            }
            MenuEvent::Char { screen, c } => {
                result.push_str(&format!("{} char {} {}\n", stamped.step, screen, c));
            }
            MenuEvent::Move { screen, to } => {
                result.push_str(&format!("{} move {} {}\n", stamped.step, screen, to));
            }
            MenuEvent::Feed { value, polls } => {
                debug_assert!(*polls >= 1);
                result.push_str(&format!("{} feed {:x} {}\n", stamped.step, value, polls));
            }
            MenuEvent::Port { key, value } => {
                debug_assert!(!key.is_empty() && !key.contains(char::is_whitespace));
                debug_assert!(!value.contains('\n'));
                debug_assert!(!value.is_empty());
                result.push_str(&format!("{} port {} {}\n", stamped.step, key, value));
            }
        }
    }
    result
}

pub fn read_events(text: &str) -> Result<Vec<Stamped>, String> {
    let mut result = Vec::new();
    let mut prev_step = 0u64;
    
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() < 3 {
            return Err(format!("line {}: missing fields", i + 1));
        }
        
        let step = u64::from_str(parts[0])
            .map_err(|_| format!("line {}: invalid step", i + 1))?;
        
        if step < prev_step {
            return Err(format!("line {}: steps must not decrease", i + 1));
        }
        prev_step = step;
        
        let verb = parts[1];
        let stamped = match verb {
            "select" => {
                if parts.len() != 4 {
                    return Err(format!("line {}: select requires 2 arguments", i + 1));
                }
                let screen = u32::from_str(parts[2])
                    .map_err(|_| format!("line {}: invalid screen", i + 1))?;
                let item = u32::from_str(parts[3])
                    .map_err(|_| format!("line {}: invalid item", i + 1))?;
                Stamped {
                    step,
                    ev: MenuEvent::Select { screen, item },
                }
            }
            "back" => {
                if parts.len() != 3 {
                    return Err(format!("line {}: back requires 1 argument", i + 1));
                }
                let screen = u32::from_str(parts[2])
                    .map_err(|_| format!("line {}: invalid screen", i + 1))?;
                Stamped {
                    step,
                    ev: MenuEvent::Back { screen },
                }
            }
            "cycle" => {
                if parts.len() != 5 {
                    return Err(format!("line {}: cycle requires 3 arguments", i + 1));
                }
                let screen = u32::from_str(parts[2])
                    .map_err(|_| format!("line {}: invalid screen", i + 1))?;
                let item = u32::from_str(parts[3])
                    .map_err(|_| format!("line {}: invalid item", i + 1))?;
                let dir = i8::from_str(parts[4])
                    .map_err(|_| format!("line {}: invalid dir", i + 1))?;
                if dir != 1 && dir != -1 {
                    return Err(format!("line {}: dir must be +1 or -1", i + 1));
                }
                Stamped {
                    step,
                    ev: MenuEvent::Cycle { screen, item, dir },
                }
            }
            "char" => {
                if parts.len() != 4 {
                    return Err(format!("line {}: char requires 2 arguments", i + 1));
                }
                let screen = u32::from_str(parts[2])
                    .map_err(|_| format!("line {}: invalid screen", i + 1))?;
                let c = u32::from_str(parts[3])
                    .map_err(|_| format!("line {}: invalid c", i + 1))?;
                Stamped {
                    step,
                    ev: MenuEvent::Char { screen, c },
                }
            }
            "move" => {
                if parts.len() != 4 {
                    return Err(format!("line {}: move requires 2 arguments", i + 1));
                }
                let screen = u32::from_str(parts[2])
                    .map_err(|_| format!("line {}: invalid screen", i + 1))?;
                let to = u32::from_str(parts[3])
                    .map_err(|_| format!("line {}: invalid to", i + 1))?;
                Stamped {
                    step,
                    ev: MenuEvent::Move { screen, to },
                }
            }
            "feed" => {
                if parts.len() != 4 {
                    return Err(format!("line {}: feed requires 2 arguments", i + 1));
                }
                let value = u32::from_str_radix(parts[2], 16)
                    .map_err(|_| format!("line {}: invalid feed value", i + 1))?;
                let polls = u32::from_str(parts[3])
                    .map_err(|_| format!("line {}: invalid poll count", i + 1))?;
                if polls == 0 {
                    return Err(format!("line {}: a feed run covers at least one poll", i + 1));
                }
                Stamped { step, ev: MenuEvent::Feed { value, polls } }
            }
            "port" => {
                if parts.len() < 4 {
                    return Err(format!("line {}: port requires at least 2 arguments", i + 1));
                }
                let key = parts[2].to_string();
                if key.contains(' ') {
                    return Err(format!("line {}: port key contains whitespace", i + 1));
                }
                // everything after "<step> port <key> ", spaces kept as written
                let head = format!("{} port {} ", parts[0], key);
                let value = if line.starts_with(&head) { line[head.len()..].to_string() } else {
                    return Err(format!("line {}: port fields must be separated by single spaces", i + 1));
                };
                if value.is_empty() {
                    return Err(format!("line {}: port value is empty", i + 1));
                }
                Stamped {
                    step,
                    ev: MenuEvent::Port { key, value },
                }
            }
            _ => {
                return Err(format!("line {}: unknown verb '{}'", i + 1, verb));
            }
        };
        result.push(stamped);
    }
    
    Ok(result)
}

/// The fed-input stream of a run as Feed events (0.2): one entry per poll in order, (step, Some(value)) where the game's
/// input was replaced, (step, None) where it was not (the game read its raw input: a gap). Equal values of consecutive
/// replaced polls make one run; a gap always ends a run, so runs on both sides of it stay apart.
pub fn feed_runs(polls: impl IntoIterator<Item = (u64, Option<u32>)>) -> Vec<Stamped> {
    let mut out: Vec<Stamped> = Vec::new();
    let mut open = false;                                // the last entry was a replaced poll (a run may grow)
    for (step, v) in polls {
        match v {
            None => open = false,
            Some(value) => {
                if open {
                    if let Some(Stamped { ev: MenuEvent::Feed { value: last, polls }, .. }) = out.last_mut() {
                        if *last == value { *polls += 1; continue; }
                    }
                }
                out.push(Stamped { step, ev: MenuEvent::Feed { value, polls: 1 } });
                open = true;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_round_trip() {
        let events = vec![
            Stamped {
                step: 1,
                ev: MenuEvent::Select { screen: 2, item: 3 },
            },
            Stamped {
                step: 2,
                ev: MenuEvent::Back { screen: 4 },
            },
            Stamped {
                step: 3,
                ev: MenuEvent::Cycle { screen: 5, item: 6, dir: 1 },
            },
            Stamped {
                step: 4,
                ev: MenuEvent::Char { screen: 7, c: 8 },
            },
            Stamped {
                step: 5,
                ev: MenuEvent::Move { screen: 9, to: 10 },
            },
            Stamped {
                step: 6,
                ev: MenuEvent::Port {
                    key: "key".to_string(),
                    value: "value with spaces".to_string(),
                },
            },
        ];

        let written = write_events(&events);
        let read = read_events(&written).unwrap();
        assert_eq!(events, read);
    }

    #[test]
    fn test_comments_and_blanks() {
        let input = "# comment\n\n1 select 2 3\n# another comment\n\n4 back 5\n\n";
        let result = read_events(input).unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].step, 1);
        assert_eq!(result[1].step, 4);
    }

    #[test]
    fn test_errors_name_their_line() {
        let ok = "1 select 2 3\n";
        for (bad, why) in [("1 unknown 2 3", "verb"), ("1 select 2", "fields"), ("x select 2 3", "step"),
                           ("1 select x 3", "screen"), ("1 select 2 x", "item"), ("1 select 2 3 4", "extra"),
                           ("1 cycle 2 3 0", "dir"), ("1 cycle 2 3 2", "dir 2"), ("1 port key ", "empty value"),
                           ("1 port key", "no value"), ("0 select 2 3", "decreasing")] {
            let e = read_events(&format!("{ok}# c\n\n{bad}\n")).expect_err(why);
            assert!(e.starts_with("line 4:"), "{why}: {e}");
        }
    }

    #[test]
    fn equal_steps_allowed_and_cycle_written_signed() {
        let evs = read_events("5 select 1 0\n5 back 1\n").unwrap();
        assert_eq!(evs.len(), 2);
        let w = write_events(&[Stamped { step: 1, ev: MenuEvent::Cycle { screen: 2, item: 3, dir: 1 } },
                               Stamped { step: 1, ev: MenuEvent::Cycle { screen: 2, item: 3, dir: -1 } }]);
        assert_eq!(w, "1 cycle 2 3 +1\n1 cycle 2 3 -1\n");
    }

    #[test]
    fn port_value_keeps_its_spaces() {
        let ev = Stamped { step: 9, ev: MenuEvent::Port { key: "res".into(), value: "1920 x  1080".into() } };
        assert_eq!(read_events(&write_events(&[ev.clone()])).unwrap(), vec![ev]);
    }

    #[test]
    fn feed_lines_round_trip_and_runs_respect_gaps() {
        let polls = vec![(10, Some(0)), (11, Some(0)), (12, Some(0x20)), (13, Some(0)), (14, None), (15, Some(0)), (16, Some(0))];
        let runs = feed_runs(polls);
        let f = |step: u64, value: u32, polls: u32| Stamped { step, ev: MenuEvent::Feed { value, polls } };
        assert_eq!(runs, vec![f(10, 0, 2), f(12, 0x20, 1), f(13, 0, 1), f(15, 0, 2)], "a gap keeps the runs on its sides apart");
        let text = write_events(&runs);
        assert_eq!(text, "10 feed 0 2\n12 feed 20 1\n13 feed 0 1\n15 feed 0 2\n");
        assert_eq!(read_events(&text).unwrap(), runs);
        assert!(feed_runs(vec![(1, None), (2, None)]).is_empty(), "nothing replaced: no feed");
        let e = read_events("1 feed 20 0\n").expect_err("polls 0");
        assert!(e.starts_with("line 1:"));
        assert!(read_events("1 feed zz 1\n").is_err());
        assert!(read_events("1 feed 20\n").is_err());
    }
}
