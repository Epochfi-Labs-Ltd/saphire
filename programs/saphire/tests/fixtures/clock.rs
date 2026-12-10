use anchor_lang::prelude::Clock;
use litesvm::LiteSVM;

pub fn travel_to_timestamp(
    svm: &mut LiteSVM,
    target_timestamp: i64,
) {
    let mut clock: Clock = svm.get_sysvar();

    assert!(
        target_timestamp >= clock.unix_timestamp,
        "Cannot travel backwards: current={}, target={}",
        clock.unix_timestamp,
        target_timestamp
    );

    if target_timestamp > clock.unix_timestamp {
        let seconds_to_advance = (target_timestamp - clock.unix_timestamp) as u64;
        let slots_to_advance = seconds_to_advance.saturating_mul(3).max(1);

        svm.warp_to_slot(clock.slot + slots_to_advance);
    }

    clock = svm.get_sysvar();
    clock.unix_timestamp = target_timestamp;
    svm.set_sysvar(&clock);

    let updated_clock: Clock = svm.get_sysvar();
    assert!(updated_clock.unix_timestamp >= target_timestamp);
}
