use super::CALLBACK_CONTEXT;
use crate::{
    proto::patchbukkit::common::Uuid as ProtoUuid,
    wit::{WitPlayer, to_wit_uuid},
};
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char};
use std::sync::atomic::{AtomicU32, Ordering};

static NATIVE_BRIDGE_WRITE_ACTIVE: AtomicU32 = AtomicU32::new(0);

const MAX_CAPTURE_BYTES: usize = 64 * 1024 * 1024;
const MAX_CAPTURE_PACKETS: usize = 4096;

struct OutboundCapture {
    player: uuid::Uuid,
    packets: Vec<Vec<u8>>,
    bytes: usize,
    failed: bool,
}

thread_local! {
    static OUTBOUND_CAPTURE: RefCell<Option<OutboundCapture>> = const { RefCell::new(None) };
    static ACTIVE_EVENT_PLAYER: Cell<Option<(uuid::Uuid, *const WitPlayer)>> = const { Cell::new(None) };
}

pub(crate) struct NativeBridgeWriteGuard;

impl NativeBridgeWriteGuard {
    pub(crate) fn enter() -> Self {
        NATIVE_BRIDGE_WRITE_ACTIVE.fetch_add(1, Ordering::AcqRel);
        Self
    }
}

impl Drop for NativeBridgeWriteGuard {
    fn drop(&mut self) {
        NATIVE_BRIDGE_WRITE_ACTIVE.fetch_sub(1, Ordering::AcqRel);
    }
}

struct RestoreOutboundCapture(Option<OutboundCapture>);

impl Drop for RestoreOutboundCapture {
    fn drop(&mut self) {
        OUTBOUND_CAPTURE.with(|slot| slot.replace(self.0.take()));
    }
}

/// Captures synchronous Java output on the writer thread, preserving pipeline order.
pub(crate) fn capture_outbound<R>(
    player: uuid::Uuid,
    dispatch: impl FnOnce() -> R,
) -> (R, Vec<Vec<u8>>, bool) {
    let previous = OUTBOUND_CAPTURE.with(|slot| {
        slot.replace(Some(OutboundCapture {
            player,
            packets: Vec::new(),
            bytes: 0,
            failed: false,
        }))
    });
    let _restore = RestoreOutboundCapture(previous);
    let result = dispatch();
    let capture = OUTBOUND_CAPTURE.with(|slot| slot.borrow_mut().take());
    let (packets, failed) = capture.map_or((Vec::new(), true), |c| (c.packets, c.failed));
    (result, packets, failed)
}

/// Returns None for sends outside the active player's synchronous dispatch.
pub(crate) fn capture_raw_packet(player: uuid::Uuid, data: &[u8]) -> Option<bool> {
    OUTBOUND_CAPTURE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let capture = slot.as_mut().filter(|capture| capture.player == player)?;
        if capture.failed
            || capture.packets.len() >= MAX_CAPTURE_PACKETS
            || data.len() > MAX_CAPTURE_BYTES.saturating_sub(capture.bytes)
        {
            capture.failed = true;
            return Some(false);
        }
        capture.bytes += data.len();
        capture.packets.push(data.to_vec());
        Some(true)
    })
}

/// Scopes an event-owned `&WitPlayer` on the current thread so Java callbacks fired during
/// early lifecycle events (such as `PlayerLoginEvent` / `PlayerJoinEvent`, before the player is
/// registered in `server.get_player_by_uuid`) can still resolve the player without leaking handles.
pub(crate) struct EventPlayerGuard<'a> {
    prev: Option<(uuid::Uuid, *const WitPlayer)>,
    _marker: std::marker::PhantomData<&'a WitPlayer>,
}

impl<'a> EventPlayerGuard<'a> {
    pub(crate) fn enter(uuid: uuid::Uuid, player: &'a WitPlayer) -> Self {
        let prev =
            ACTIVE_EVENT_PLAYER.with(|c| c.replace(Some((uuid, std::ptr::from_ref(player)))));
        Self {
            prev,
            _marker: std::marker::PhantomData,
        }
    }
}

impl Drop for EventPlayerGuard<'_> {
    fn drop(&mut self) {
        ACTIVE_EVENT_PLAYER.with(|c| c.set(self.prev));
    }
}

#[must_use]
pub(crate) fn is_in_native_bridge_write() -> bool {
    NATIVE_BRIDGE_WRITE_ACTIVE.load(Ordering::Acquire) > 0
}

#[must_use]
pub fn get_string(str_ptr: *const c_char) -> String {
    unsafe { CStr::from_ptr(str_ptr).to_string_lossy().into_owned() }
}

pub fn with_player_uuid<F, R>(player_uuid: uuid::Uuid, f: F) -> Option<R>
where
    F: FnOnce(&WitPlayer) -> R,
{
    let ctx = CALLBACK_CONTEXT.get()?;
    if let Some(player) = ctx.server.get_player_by_uuid(to_wit_uuid(player_uuid)) {
        return Some(f(&player));
    }

    let scoped_ptr = ACTIVE_EVENT_PLAYER.with(|c| match c.get() {
        Some((id, ptr)) if id == player_uuid => Some(ptr),
        _ => None,
    });
    scoped_ptr.map(|ptr| {
        // SAFETY: `EventPlayerGuard` guarantees `ptr` stays valid for the duration of the
        // enclosing event callback on this thread.
        f(unsafe { &*ptr })
    })
}

pub fn with_player<F, R>(proto_uuid: Option<&ProtoUuid>, f: F) -> Option<R>
where
    F: FnOnce(&WitPlayer) -> R,
{
    let uuid_str = &proto_uuid?.value;
    let player_uuid = uuid::Uuid::parse_str(uuid_str).ok()?;
    with_player_uuid(player_uuid, f)
}
