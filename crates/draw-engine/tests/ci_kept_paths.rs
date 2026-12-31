//! Which paths an engine keeps from one repaint to the next.

use draw_engine::render::kept_paths::Kept;

/// Paints `keys` from `kept` and says which of them had to be made.
fn painted(kept: &mut Kept<u64>, keys: impl IntoIterator<Item = u64>, room: usize) -> Vec<u64> {
    let mut made = Vec::new();
    for key in keys {
        assert_eq!(
            *kept.get_or_make(key, || {
                made.push(key);
                key * 10
            }),
            key * 10
        );
    }
    kept.sweep(room);
    made
}

#[test]
fn a_path_is_made_once_and_kept_while_there_is_room() {
    let mut kept = Kept::default();
    assert_eq!(painted(&mut kept, [1, 2, 1, 3], 3), [1, 2, 3]);
    assert!(painted(&mut kept, [1], 3).is_empty());
    assert_eq!(kept.len(), 3, "what was not painted is still there");
    assert!(kept.has(2) && painted(&mut kept, [2, 3], 3).is_empty());
}

#[test]
fn past_its_room_only_what_the_last_repaint_painted_stays() {
    let mut kept = Kept::default();
    painted(&mut kept, [1, 2, 3], 3);
    assert_eq!(painted(&mut kept, [3, 4], 3), [4]);
    assert_eq!(kept.len(), 2);
    assert!(
        kept.has(3) && kept.has(4),
        "whatever the room, those are painted"
    );
    painted(&mut kept, [1, 2, 3, 4], 0);
    assert_eq!(kept.len(), 4, "even when there is none");
}
