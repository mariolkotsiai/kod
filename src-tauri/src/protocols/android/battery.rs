//! Battery figures that Android reports outside `dumpsys battery`.
//!
//! Android 16 does not let the adb shell read the kernel's battery files
//! (`/sys/class/power_supply/battery/*` gives "Permission denied": SELinux), so the charge-cycle
//! count and the full-charge capacity are read from what Android itself prints:
//! * `dumpsys activity broadcasts`: the sticky `BATTERY_CHANGED` broadcast carries
//!   `android.os.extra.CYCLE_COUNT` (Android 14 and later);
//! * `dumpsys batterystats`: "Last learned battery capacity" is the full-charge capacity the
//!   battery last reported (`chargeFullUah` in Android's `BatteryStatsImpl`).
//!
//! "Estimated battery capacity" in `dumpsys batterystats` is NOT used as the design capacity:
//! Android recomputes it from the charge counter after every full charge, so a health percentage
//! based on it could be wrong.
//!
//! The parsers are pure functions so they can be tested without a phone.

use crate::core::pal::find_value;

/// First line of the current battery state in `dumpsys activity broadcasts` (trimmed).
const STICKY_BATTERY_CHANGED: &str = "* Sticky action android.intent.action.BATTERY_CHANGED:";
const CYCLE_COUNT_EXTRA: &str = "android.os.extra.CYCLE_COUNT=";

/// Reads the charge-cycle count from `dumpsys activity broadcasts` output: the
/// `android.os.extra.CYCLE_COUNT` extra of the first sticky `BATTERY_CHANGED` broadcast, which is
/// the current battery state (older, sent broadcasts listed above it are ignored).
/// `None` when it is missing or not a plain number (e.g. `-1`).
pub fn parse_sticky_cycle_count(raw: &str) -> Option<u32> {
    let mut lines = raw.lines().map(str::trim);
    lines
        .by_ref()
        .find(|line| *line == STICKY_BATTERY_CHANGED)?;
    // The block ends where the next sticky broadcast (or the next user's list) starts.
    let extras = lines
        .take_while(|line| !line.starts_with("* ") && !line.starts_with("Sticky broadcasts"))
        .find(|line| line.starts_with("extras:"))?;
    let value = &extras[extras.find(CYCLE_COUNT_EXTRA)? + CYCLE_COUNT_EXTRA.len()..];
    let digits_end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    value[..digits_end].parse().ok()
}

/// Reads `Last learned battery capacity: 4327 mAh` from `dumpsys batterystats` output.
/// Android prints the line only when the value is known.
pub fn parse_learned_capacity_mah(raw: &str) -> Option<u32> {
    find_value(raw, "Last learned battery capacity")?
        .strip_suffix("mAh")?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|mah| *mah > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real `dumpsys activity broadcasts` excerpt from a POCO F6 (Android 16, HyperOS),
    /// 2026-12-05: one sent broadcast from the history, then the sticky list. The history value
    /// was changed to 900 to show that only the sticky (current) state counts.
    const BROADCASTS: &str = "\
>       BroadcastRecord{be2afd8 android.intent.action.BATTERY_CHANGED/u-1} to user -1
>       Intent { act=android.intent.action.BATTERY_CHANGED flg=0x60000010 (has extras) }
          extras: Bundle[{android.os.extra.CAPACITY_LEVEL=-1, technology=Li-poly, level=73, android.os.extra.CYCLE_COUNT=900, invalid_charger=0, battery_low=false}]

  Sticky broadcasts for user -1:
  * Sticky action android.net.wifi.WIFI_STATE_CHANGED:
    Intent: act=android.net.wifi.WIFI_STATE_CHANGED flg=0x4000010 xflg=0x4 [D]
      originalCallingUid: 1000

      extras: Bundle[{previous_wifi_state=2, wifi_state=3}]
  * Sticky action android.intent.action.BATTERY_CHANGED:
    Intent: act=android.intent.action.BATTERY_CHANGED flg=0x60000010 [D]
      originalCallingUid: 1000

      extras: Bundle[{android.os.extra.CAPACITY_LEVEL=-1, technology=Li-poly, icon-small=17304045, max_charging_voltage=5000000, health=2, max_charging_current=500000, status=2, plugged=2, present=true, android.os.extra.CHARGING_STATUS=0, seq=4290, charge_counter=3023000, level=73, scale=100, temperature=231, voltage=4053, android.os.extra.CYCLE_COUNT=917, invalid_charger=0, battery_low=false}]
  * Sticky action miui.intent.action.ACTION_SOC_DECIMAL:
    Intent: act=miui.intent.action.ACTION_SOC_DECIMAL flg=0x31000010 xflg=0x4
      originalCallingUid: 1000

      extras: Bundle[{miui.intent.extra.soc_decimal_rate=35, miui.intent.extra.soc_decimal=51}]
";

    #[test]
    fn reads_the_current_cycle_count() {
        assert_eq!(parse_sticky_cycle_count(BROADCASTS), Some(917));
        // Same output with Windows line ends.
        let crlf = BROADCASTS.replace('\n', "\r\n");
        assert_eq!(parse_sticky_cycle_count(&crlf), Some(917));
    }

    #[test]
    fn no_cycle_count_without_the_sticky_extra() {
        // Phones before Android 14 have no CYCLE_COUNT extra.
        let older = BROADCASTS.replace("android.os.extra.CYCLE_COUNT=917, ", "");
        assert_eq!(parse_sticky_cycle_count(&older), None);
        // The value of the next sticky broadcast never counts as this one's.
        let next_block_only = "\
  * Sticky action android.intent.action.BATTERY_CHANGED:
    Intent: act=android.intent.action.BATTERY_CHANGED flg=0x60000010 [D]
      extras: Bundle[mParcelledData.dataSize=412]
  * Sticky action some.other.ACTION:
      extras: Bundle[{android.os.extra.CYCLE_COUNT=5}]
";
        assert_eq!(parse_sticky_cycle_count(next_block_only), None);
        // Unknown (-1) and empty output.
        let unknown = BROADCASTS.replace("CYCLE_COUNT=917", "CYCLE_COUNT=-1");
        assert_eq!(parse_sticky_cycle_count(&unknown), None);
        assert_eq!(parse_sticky_cycle_count(""), None);
        // Only the history, no sticky list.
        let history_only = BROADCASTS
            .split("  Sticky broadcasts")
            .next()
            .unwrap_or_default();
        assert_eq!(parse_sticky_cycle_count(history_only), None);
    }

    #[test]
    fn reads_the_learned_capacity() {
        // Real `dumpsys batterystats` excerpt from the same phone, 2026-12-05.
        let raw = "\
Statistics since last charge:
  System starts: 0, currently on battery: false
  Estimated battery capacity: 5000 mAh
  Last learned battery capacity: 4327 mAh
  Min learned battery capacity: 4327 mAh
  Max learned battery capacity: 4327 mAh
";
        assert_eq!(parse_learned_capacity_mah(raw), Some(4327));
        // "Estimated battery capacity" alone is never used.
        assert_eq!(
            parse_learned_capacity_mah("  Estimated battery capacity: 5000 mAh\n"),
            None
        );
        assert_eq!(parse_learned_capacity_mah(""), None);
        assert_eq!(
            parse_learned_capacity_mah("  Last learned battery capacity: abc mAh\n"),
            None
        );
    }
}
