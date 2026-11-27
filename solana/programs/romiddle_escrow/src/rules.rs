pub const ITEM_UNKNOWN: u8 = 0;
pub const ITEM_HAS: u8 = 1;
pub const ITEM_NONE: u8 = 2;
pub const ITEM_HIDDEN: u8 = 3;

pub const FILLER_UNKNOWN: u8 = 0;
pub const FILLER_ABSENT: u8 = 1;
pub const FILLER_BACK_HELD: u8 = 2;
pub const FILLER_BACK_UNHELD: u8 = 3;

pub const STATE_ACTIVE: u8 = 1;
pub const STATE_DELIVERED: u8 = 2;
pub const STATE_RELEASED: u8 = 3;
pub const STATE_REFUNDED: u8 = 4;

pub const REASON_NOT_DELIVERED: u8 = 1;
pub const REASON_ITEM_MOVED: u8 = 2;
pub const REASON_REVERSED: u8 = 3;
pub const REASON_STUCK: u8 = 4;
pub const REASON_RETURNED: u8 = 5;

pub const TRADE_WINDOW: i64 = 20 * 60;
pub const NOT_DELIVERED_CONFIRM: i64 = 30 * 60;
pub const PRIVATE_GRACE: i64 = 30 * 60;
pub const SELLER_UNREADABLE_AFTER: i64 = 24 * 3600;
pub const STUCK_AFTER: i64 = 14 * 24 * 3600;
pub const FILLER_GAP_MAX: i64 = 44 * 3600;
pub const REPORT_GRACE: i64 = 3 * 3600;
pub const MAX_FUTURE_SKEW: i64 = 10 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clocks {
    pub state: u8,
    pub filler_seen: bool,
    pub warranty: u32,
    pub funded_at: i64,
    pub delivered_at: i64,
    pub last_observed_at: i64,
    pub private_since: i64,
    pub not_delivered_since: i64,
    pub gone_since: i64,
    pub last_no_filler_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Delivered,
    Release { warranty_void: bool },
    Refund { reason: u8, flag: bool },
}

pub fn observe(c: &mut Clocks, at: i64, seller: u8, buyer: u8, filler: u8) -> Outcome {
    if c.state != STATE_ACTIVE && c.state != STATE_DELIVERED {
        return Outcome::None;
    }
    if seller > ITEM_HIDDEN || buyer > ITEM_HIDDEN || filler > FILLER_BACK_UNHELD {
        return Outcome::None;
    }
    if at <= c.last_observed_at || at < c.funded_at {
        return Outcome::None;
    }
    c.last_observed_at = at;
    if c.state == STATE_ACTIVE {
        observe_active(c, at, seller, buyer, filler)
    } else {
        observe_warranty(c, at, seller, buyer, filler)
    }
}

fn observe_active(c: &mut Clocks, at: i64, seller: u8, buyer: u8, filler: u8) -> Outcome {
    if buyer == ITEM_HAS {
        c.delivered_at = at;
        c.not_delivered_since = 0;
        c.gone_since = 0;
        c.private_since = 0;
        if c.warranty == 0 {
            c.state = STATE_RELEASED;
            return Outcome::Release { warranty_void: false };
        }
        c.state = STATE_DELIVERED;
        if filler == FILLER_ABSENT {
            c.last_no_filler_at = at;
        }
        return Outcome::Delivered;
    }
    if seller == ITEM_NONE && buyer == ITEM_HIDDEN {
        c.not_delivered_since = 0;
        c.gone_since = 0;
        if c.private_since == 0 {
            c.private_since = at;
        } else if at - c.private_since >= PRIVATE_GRACE {
            c.state = STATE_RELEASED;
            return Outcome::Release { warranty_void: true };
        }
        return Outcome::None;
    }
    c.private_since = 0;
    if at < c.funded_at + TRADE_WINDOW {
        return Outcome::None;
    }
    if seller == ITEM_HAS {
        c.gone_since = 0;
        if c.not_delivered_since == 0 {
            c.not_delivered_since = at;
        } else if at - c.not_delivered_since >= NOT_DELIVERED_CONFIRM {
            c.state = STATE_REFUNDED;
            return Outcome::Refund { reason: REASON_NOT_DELIVERED, flag: false };
        }
        return Outcome::None;
    }
    c.not_delivered_since = 0;
    let seller_unreadable = seller == ITEM_UNKNOWN || seller == ITEM_HIDDEN;
    let gone = buyer == ITEM_NONE
        && (seller == ITEM_NONE || (seller_unreadable && at >= c.funded_at + SELLER_UNREADABLE_AFTER));
    if !gone {
        c.gone_since = 0;
        return Outcome::None;
    }
    if c.gone_since == 0 {
        c.gone_since = at;
        return Outcome::None;
    }
    if at - c.gone_since >= NOT_DELIVERED_CONFIRM {
        c.state = STATE_REFUNDED;
        return Outcome::Refund { reason: REASON_ITEM_MOVED, flag: true };
    }
    Outcome::None
}

fn observe_warranty(c: &mut Clocks, at: i64, seller: u8, buyer: u8, filler: u8) -> Outcome {
    if at > c.delivered_at + c.warranty as i64 {
        return Outcome::None;
    }
    if seller == ITEM_HAS && buyer != ITEM_HAS {
        if c.not_delivered_since == 0 {
            c.not_delivered_since = at;
        } else if at - c.not_delivered_since >= NOT_DELIVERED_CONFIRM {
            c.state = STATE_REFUNDED;
            return Outcome::Refund { reason: REASON_RETURNED, flag: true };
        }
        return Outcome::None;
    }
    if seller == ITEM_NONE {
        c.not_delivered_since = 0;
    }
    if buyer == ITEM_UNKNOWN || buyer == ITEM_HIDDEN {
        return Outcome::None;
    }
    if filler == FILLER_ABSENT {
        c.last_no_filler_at = at;
        return Outcome::None;
    }
    if c.filler_seen {
        return Outcome::None;
    }
    if filler == FILLER_BACK_HELD {
        c.filler_seen = true;
        return Outcome::None;
    }
    if filler == FILLER_BACK_UNHELD {
        if buyer == ITEM_NONE && c.last_no_filler_at != 0 && at - c.last_no_filler_at < FILLER_GAP_MAX {
            c.state = STATE_REFUNDED;
            return Outcome::Refund { reason: REASON_REVERSED, flag: true };
        }
        c.filler_seen = true;
    }
    Outcome::None
}

pub fn release_due(c: &Clocks, now: i64) -> bool {
    c.state == STATE_DELIVERED && now >= c.delivered_at + c.warranty as i64 + REPORT_GRACE
}

pub fn stuck(c: &Clocks, now: i64) -> bool {
    c.state == STATE_ACTIVE && now >= c.funded_at + STUCK_AFTER
}

pub fn valid_warranty(w: u32) -> bool {
    matches!(w, 0 | 86_400 | 259_200 | 604_800)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_800_000_000;
    fn order(warranty: u32) -> Clocks {
        Clocks { state: STATE_ACTIVE, warranty, funded_at: T0, ..Default::default() }
    }

    #[test]
    fn no_warranty_pays_on_delivery() {
        let mut c = order(0);
        assert_eq!(observe(&mut c, T0 + 180, ITEM_NONE, ITEM_HAS, FILLER_ABSENT), Outcome::Release { warranty_void: false });
        assert_eq!(c.state, STATE_RELEASED);
    }

    #[test]
    fn delivery_needs_the_item_at_the_buyer() {
        let mut c = order(0);
        assert_eq!(observe(&mut c, T0 + 180, ITEM_NONE, ITEM_UNKNOWN, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(c.state, STATE_ACTIVE);
    }

    #[test]
    fn private_for_thirty_minutes_pays_the_seller() {
        let mut c = order(604_800);
        observe(&mut c, T0 + 300, ITEM_NONE, ITEM_HIDDEN, FILLER_UNKNOWN);
        assert_eq!(observe(&mut c, T0 + 300 + 29 * 60, ITEM_NONE, ITEM_HIDDEN, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 300 + 30 * 60, ITEM_NONE, ITEM_HIDDEN, FILLER_UNKNOWN), Outcome::Release { warranty_void: true });
    }

    #[test]
    fn a_failed_buyer_lookup_never_pays_the_seller() {
        let mut c = order(0);
        for i in 1..=6 {
            assert_eq!(observe(&mut c, T0 + i * 20 * 60, ITEM_NONE, ITEM_UNKNOWN, FILLER_UNKNOWN), Outcome::None);
        }
        assert_eq!(c.state, STATE_ACTIVE);
        assert_eq!(c.private_since, 0);
    }

    #[test]
    fn the_copy_back_at_the_seller_during_the_warranty_refunds() {
        let mut c = order(604_800);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert_eq!(observe(&mut c, T0 + 2 * 86_400, ITEM_HAS, ITEM_NONE, FILLER_BACK_HELD), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 2 * 86_400 + 1800, ITEM_HAS, ITEM_HIDDEN, FILLER_UNKNOWN), Outcome::Refund { reason: REASON_RETURNED, flag: true });
    }

    #[test]
    fn a_sighting_at_the_seller_before_delivery_does_not_count_after() {
        let mut c = order(86_400);
        observe(&mut c, T0 + 25 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN);
        observe(&mut c, T0 + 40 * 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert_eq!(c.not_delivered_since, 0);
        assert_eq!(observe(&mut c, T0 + 5 * 3600, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        observe(&mut c, T0 + 6 * 3600, ITEM_NONE, ITEM_NONE, FILLER_ABSENT);
        assert_eq!(observe(&mut c, T0 + 7 * 3600, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(c.state, STATE_DELIVERED);
    }

    #[test]
    fn unknown_codes_are_ignored() {
        let mut c = order(0);
        assert_eq!(observe(&mut c, T0 + 300, ITEM_NONE, 4, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 300, 9, ITEM_HAS, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(c.last_observed_at, 0);
    }

    #[test]
    fn not_delivered_needs_two_sightings() {
        let mut c = order(0);
        assert_eq!(observe(&mut c, T0 + 300, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 20 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 49 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 50 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::Refund { reason: REASON_NOT_DELIVERED, flag: false });
    }

    #[test]
    fn one_glitch_cannot_refund() {
        let mut c = order(0);
        observe(&mut c, T0 + 21 * 60, ITEM_NONE, ITEM_NONE, FILLER_UNKNOWN);
        observe(&mut c, T0 + 40 * 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN);
        assert_eq!(observe(&mut c, T0 + 55 * 60, ITEM_NONE, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(c.state, STATE_ACTIVE);
    }

    #[test]
    fn item_at_neither_side_refunds_and_flags() {
        let mut c = order(0);
        observe(&mut c, T0 + 21 * 60, ITEM_NONE, ITEM_NONE, FILLER_UNKNOWN);
        assert_eq!(observe(&mut c, T0 + 51 * 60, ITEM_NONE, ITEM_NONE, FILLER_UNKNOWN), Outcome::Refund { reason: REASON_ITEM_MOVED, flag: true });
    }

    #[test]
    fn reversal_inside_the_warranty_refunds() {
        let mut c = order(604_800);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        observe(&mut c, T0 + 60 + 86_400, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert_eq!(observe(&mut c, T0 + 60 + 86_400 + 3600, ITEM_UNKNOWN, ITEM_NONE, FILLER_BACK_UNHELD), Outcome::Refund { reason: REASON_REVERSED, flag: true });
    }

    #[test]
    fn a_held_filler_never_counts_later() {
        let mut c = order(604_800);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        observe(&mut c, T0 + 3660, ITEM_NONE, ITEM_NONE, FILLER_BACK_HELD);
        assert_eq!(observe(&mut c, T0 + 3 * 86_400, ITEM_NONE, ITEM_NONE, FILLER_BACK_UNHELD), Outcome::None);
        assert_eq!(c.state, STATE_DELIVERED);
    }

    #[test]
    fn a_long_blind_gap_proves_nothing() {
        let mut c = order(604_800);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        observe(&mut c, T0 + 3660, ITEM_NONE, ITEM_UNKNOWN, FILLER_UNKNOWN);
        assert_eq!(observe(&mut c, T0 + 3660 + 44 * 3600, ITEM_NONE, ITEM_NONE, FILLER_BACK_UNHELD), Outcome::None);
        assert!(c.filler_seen);
    }

    #[test]
    fn after_the_warranty_nothing_counts() {
        let mut c = order(86_400);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        observe(&mut c, T0 + 60 + 82_800, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert_eq!(observe(&mut c, T0 + 60 + 90_000, ITEM_UNKNOWN, ITEM_NONE, FILLER_BACK_UNHELD), Outcome::None);
    }

    #[test]
    fn stale_and_replayed_observations_are_ignored() {
        let mut c = order(86_400);
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert_eq!(observe(&mut c, T0 + 30, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(observe(&mut c, T0 + 60, ITEM_HAS, ITEM_NONE, FILLER_UNKNOWN), Outcome::None);
        assert_eq!(c.state, STATE_DELIVERED);
        let mut d = order(0);
        assert_eq!(observe(&mut d, T0 - 100, ITEM_NONE, ITEM_HAS, FILLER_ABSENT), Outcome::None);
    }

    #[test]
    fn deadlines() {
        let mut c = order(86_400);
        assert!(!stuck(&c, T0 + STUCK_AFTER - 1));
        assert!(stuck(&c, T0 + STUCK_AFTER));
        observe(&mut c, T0 + 60, ITEM_NONE, ITEM_HAS, FILLER_ABSENT);
        assert!(!release_due(&c, T0 + 60 + 86_400 + REPORT_GRACE - 1));
        assert!(release_due(&c, T0 + 60 + 86_400 + REPORT_GRACE));
        assert!(valid_warranty(0) && valid_warranty(86_400) && valid_warranty(259_200) && valid_warranty(604_800));
        assert!(!valid_warranty(1_209_600) && !valid_warranty(1));
    }
}
