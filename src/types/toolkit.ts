export type Platform = "Android" | "Apple";
export type BackupMode = "Selective" | "FullData" | "FullImage";
export type RestoreMode = "Selective" | "FullData" | "FullImage";
export type SlotName = "Slot0" | "Slot1";

export interface SlotStatus {
  slot: SlotName;
  occupied: boolean;
  device_id: string | null;
  platform: Platform | null;
  /** Name reported by the phone: the commercial name ("POCO F6") when known, else the model. */
  display_name: string | null;
}

/** Connection state of an Android phone, as reported by `adb devices`. */
export type AdbState =
  | "Device"
  | "Unauthorized"
  | "Offline"
  | "NoPermissions"
  | "NotBootedNormally"
  | "Unknown";

/** Which adb KOD runs. Every field is null when adb did not report it. */
export interface AdbToolInfo {
  version: string | null;
  path: string | null;
}

export interface AndroidCandidate {
  serial: string;
  state: AdbState;
  /** Commercial name ("POCO F6") when the phone reports one, else adb's model ("24069PC21G"). */
  model: string | null;
  /** The slot this phone is attached to, or null. */
  attached_slot: SlotName | null;
}

export interface AndroidScan {
  /** null = adb is not installed (then `devices` is empty). */
  adb: AdbToolInfo | null;
  devices: AndroidCandidate[];
}

/** Every field is nullable: null means "not measured on this device", never a made-up value. */
export interface BatteryTelemetry {
  level_percent: number | null;
  health_percent: number | null;
  cycle_count: number | null;
  /** What the battery holds when full, as last measured by the phone (mAh). */
  full_charge_capacity_mah: number | null;
  temperature_celsius: number | null;
}

export interface StorageBreakdown {
  total_bytes: number;
  used_bytes: number;
  system_bytes: number | null;
}

export interface DigitizerMatrixResult {
  rows: number;
  cols: number;
  dead_zones_detected: number;
  passed: boolean;
}

export interface DiagnosticsReport {
  device_id: string;
  slot: SlotName;
  platform: Platform;
  thermals: { zone: string; celsius: number }[];
  battery: BatteryTelemetry;
  /** null = not measured */
  storage: StorageBreakdown | null;
  sensors: { sensor_name: string; operational: boolean; detail: string }[];
  /** null = not measured */
  digitizer: DigitizerMatrixResult | null;
}

export interface BackupResult {
  archive_path: string;
  sha256_hex: string;
  size_bytes: number;
  encrypted: boolean;
  /** Items in the archive (Android contacts backup: phone numbers saved); null = not counted. */
  item_count: number | null;
}

export interface RestoreResult {
  verified_sha256: string;
  restored_items: number;
}
