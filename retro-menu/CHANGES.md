# retro-menu changes

## 0.2.0 (2026-12-18, agreed with reNowhere)
- `MenuEvent::Feed { value, polls }`, text `<step> feed <value hex> <polls>`: the fed-input stream (what the game's
  decision input got per poll, run-length encoded). A poll no Feed run covers was not replaced (raw input), which is not
  the same as `feed 0 n`. `feed_runs` builds the runs; a gap always ends a run. A 0.1 reader rejects the new verb.

## 0.1.0 (2026-12-18)
- Interface v1: events (executor-level menu events, text form), state compare (Snapshot, StateSpec, Diff, MapSnapshot).
