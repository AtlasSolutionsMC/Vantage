use std::cell::RefCell;
use uuid::Uuid;

struct Capture {
    player: Uuid,
    packets: Vec<(bool, Vec<u8>)>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

struct Restore(Option<Capture>);

impl Drop for Restore {
    fn drop(&mut self) {
        ACTIVE.with(|active| {
            active.replace(self.0.take());
        });
    }
}

/// Collect only writes made by the synchronous Java pipeline invocation.
pub(crate) fn collect<T>(player: Uuid, f: impl FnOnce() -> T) -> (T, Vec<(bool, Vec<u8>)>) {
    let _restore = Restore(ACTIVE.with(|active| {
        active.replace(Some(Capture {
            player,
            packets: Vec::new(),
        }))
    }));
    let result = f();
    let packets = ACTIVE.with(|active| {
        active
            .borrow_mut()
            .as_mut()
            .map_or_else(Vec::new, |c| std::mem::take(&mut c.packets))
    });
    (result, packets)
}

/// Tagged writes outside the invocation are deferred and cannot replace its packet.
pub(crate) fn record(player: Uuid, bytes: &[u8], kind: i32) -> bool {
    if kind == 0 {
        return false;
    }
    ACTIVE.with(|active| {
        if let Some(capture) = active.borrow_mut().as_mut().filter(|c| c.player == player) {
            capture.packets.push((kind == 2, bytes.to_vec()));
        } else {
            tracing::warn!(%player, "Discarding deferred virtual-channel write");
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::{collect, record};
    use uuid::Uuid;

    #[test]
    fn captures_only_tagged_writes_for_the_current_player() {
        let player = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let (_, packets) = collect(player, || {
            assert!(!record(player, &[0], 0));
            assert!(record(other, &[9], 2));
            assert!(record(player, &[1], 1));
            let (_, nested) = collect(other, || assert!(record(other, &[2], 2)));
            assert_eq!(nested, vec![(true, vec![2])]);
            assert!(record(player, &[3], 2));
        });
        assert_eq!(packets, vec![(false, vec![1]), (true, vec![3])]);
        assert!(record(player, &[4], 2));
    }
}
