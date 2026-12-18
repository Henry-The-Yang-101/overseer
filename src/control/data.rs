use serde::Deserialize;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Wifi,
    Bluetooth,
    Display,
    Sound,
    NowPlaying,
}
impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Wifi,
        Self::Bluetooth,
        Self::Display,
        Self::Sound,
        Self::NowPlaying,
    ];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|v| *v == self).unwrap()
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Wifi => "Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Display => "Display",
            Self::Sound => "Sound",
            Self::NowPlaying => "Now Playing",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "bluetooth" => Self::Bluetooth,
            "display" => Self::Display,
            "sound" => Self::Sound,
            "now-playing" => Self::NowPlaying,
            _ => Self::default(),
        }
    }
    pub fn step(self, n: i32) -> Self {
        Self::ALL[(self.index() as i32 + n).rem_euclid(5) as usize]
    }
    pub fn hints(self) -> &'static str {
        match self {
            Self::Wifi => "s speed test / cancel   Tab tabs   ? help",
            Self::Bluetooth => {
                "↑↓ device   drag/[] orbit   0 auto   b style   d details   x case   Tab tabs   r refresh"
            }
            Self::Display => "↑↓ displays   Tab tabs   r refresh   ? help",
            Self::Sound => {
                "a apps   ↑↓ device   i/o input/output   Enter set   ± volume   m mute   e capture"
            }
            Self::NowPlaying => {
                "↑↓ players   j prev   k play/pause   l next   ←→ seek   b art   Tab tabs"
            }
        }
    }
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Wifi {
    pub powered: bool,
    pub connected: bool,
    pub interface: String,
    pub status: String,
    pub ssid: Option<String>,
    pub bssid: Option<String>,
    pub country: Option<String>,
    pub mac: Option<String>,
    pub rssi: Option<i32>,
    pub noise: Option<i32>,
    pub tx_mbps: Option<f64>,
    pub channel: Option<u32>,
    pub band: Option<String>,
    pub width: Option<u32>,
    pub phy: Option<String>,
    pub security: Option<String>,
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    pub primary_interface: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub struct Bluetooth {
    pub powered: Option<bool>,
    pub devices: Vec<Device>,
}
impl Bluetooth {
    pub fn connected(&self) -> impl Iterator<Item = &Device> {
        self.devices.iter().filter(|device| device.connected)
    }

    // pmset uses accessory UUIDs, while system_profiler reports Bluetooth addresses.
    // Require a unique name and hardware ID match in both reports.
    #[cfg(target_os = "macos")]
    pub(super) fn fill_batteries(&mut self, bytes: &[u8]) {
        #[derive(Deserialize)]
        struct Accessory {
            #[serde(rename = "Name")]
            name: String,
            #[serde(rename = "Vendor ID")]
            vendor: u32,
            #[serde(rename = "Product ID")]
            product: u32,
            #[serde(rename = "Transport Type")]
            transport: String,
            #[serde(rename = "Is Present")]
            present: Option<bool>,
            #[serde(rename = "Part Identifier")]
            part: Option<String>,
            #[serde(rename = "Current Capacity")]
            current: u32,
            #[serde(rename = "Max Capacity")]
            max: u32,
        }
        fn hardware_id(s: &Option<String>) -> Option<u32> {
            let s = s.as_deref()?.trim();
            u32::from_str_radix(s.trim_start_matches("0x"), 16).ok()
        }
        let Ok(xml) = std::str::from_utf8(bytes) else {
            return;
        };
        // Each power source is a separate XML plist, including the Mac's own battery.
        let mut levels = std::collections::HashMap::new();
        for source in xml.split_inclusive("</plist>") {
            let Ok(b) = plist::from_reader_xml::<_, Accessory>(source.trim().as_bytes()) else {
                continue;
            };
            if !b.transport.starts_with("Bluetooth")
                || b.present == Some(false)
                || b.max == 0
                || b.current > b.max
            {
                continue;
            }
            let part = b.part.as_deref().unwrap_or("Main");
            let name = if part == "Case" {
                b.name.strip_suffix(" Case").unwrap_or(&b.name)
            } else {
                &b.name
            };
            let mut matches = self.devices.iter().enumerate().filter(|(_, d)| {
                d.name == name.trim()
                    && hardware_id(&d.vendor) == Some(b.vendor)
                    && hardware_id(&d.product) == Some(b.product)
            });
            let Some((i, d)) = matches.next() else {
                continue;
            };
            if !d.connected || matches.next().is_some() {
                continue;
            }
            let pct = (100. * f64::from(b.current) / f64::from(b.max)).round() as u8;
            levels
                .entry((i, part.to_owned()))
                .and_modify(|v| *v = None)
                .or_insert(Some(pct));
        }
        for ((i, part), level) in levels {
            let d = &mut self.devices[i];
            let field = match part.as_str() {
                "Main" => &mut d.battery,
                "Left" => &mut d.left,
                "Right" => &mut d.right,
                "Case" => &mut d.case,
                _ => continue,
            };
            *field = field.or(level);
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub firmware: Option<String>,
    pub case_firmware: Option<String>,
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub rssi: Option<i32>,
    pub services: Option<String>,
}
impl Device {
    pub fn model(&self) -> &'static str {
        let n = self.name.to_lowercase();
        if n.contains("airpods") {
            "airpods-pro"
        } else if n.contains("buds") {
            "buds-fe"
        } else if n.contains("1000xm5") {
            "sony-xm5"
        } else if n.contains("mx master") {
            "mx-master-3s"
        } else if n.contains("aula") {
            "aula-f99"
        } else if n.contains("keychron") {
            "keychron-k8"
        } else if n.contains("ipad mini") {
            "ipad-mini"
        } else if n.contains("ipad") {
            "ipad-pro"
        } else if n.contains("iphone") {
            "iphone"
        } else if self.kind.to_lowercase().contains("keyboard") {
            "keychron-k8"
        } else if n.contains("mouse") || self.kind.to_lowercase().contains("mouse") {
            "mouse"
        } else if self.kind.to_lowercase().contains("head") {
            "sony-xm5"
        } else {
            "generic"
        }
    }
}
pub fn bluetooth_json(bytes: &[u8]) -> Result<Bluetooth, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let root = value["SPBluetoothDataType"]
        .as_array()
        .and_then(|v| v.first())
        .ok_or("Bluetooth inventory unavailable")?;
    let powered = match root["controller_properties"]["controller_state"].as_str() {
        Some("attrib_on") => Some(true),
        Some("attrib_off") => Some(false),
        _ => None,
    };
    let mut devices = vec![];
    for (key, connected) in [("device_connected", true), ("device_not_connected", false)] {
        for entry in root[key].as_array().into_iter().flatten() {
            for (name, d) in entry.as_object().into_iter().flatten() {
                let s = |key: &str| d[key].as_str().map(str::to_owned);
                let pct = |key: &str| {
                    d[key]
                        .as_u64()
                        .and_then(|v| u8::try_from(v).ok())
                        .or_else(|| d[key].as_str()?.trim_end_matches('%').parse::<u8>().ok())
                        .filter(|v| *v <= 100)
                };
                let Some(id) = s("device_address") else {
                    continue;
                };
                devices.push(Device {
                    id,
                    name: name.trim().into(),
                    connected: connected && powered != Some(false),
                    kind: s("device_minorType").unwrap_or_else(|| "Device".into()),
                    battery: pct("device_batteryLevel").or_else(|| pct("device_batteryLevelMain")),
                    left: pct("device_batteryLevelLeft"),
                    right: pct("device_batteryLevelRight"),
                    case: pct("device_batteryLevelCase"),
                    firmware: s("device_firmwareVersion"),
                    case_firmware: s("device_caseVersion"),
                    vendor: s("device_vendorID"),
                    product: s("device_productID"),
                    rssi: d["device_rssi"]
                        .as_i64()
                        .map(|v| v as i32)
                        .or_else(|| s("device_rssi")?.parse().ok()),
                    services: s("device_services"),
                });
            }
        }
    }
    // Stable ordering preserves navigation when a connection changes.
    let mut seen = std::collections::HashSet::new();
    devices.retain(|d| seen.insert(d.id.clone()));
    devices.sort_by_key(|d| (d.name.to_lowercase(), d.id.clone()));
    Ok(Bluetooth { powered, devices })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn accessory_power_only_fills_missing_unambiguous_bluetooth_levels() {
        let mut bt = bluetooth_json(br#"{"SPBluetoothDataType":[{"device_connected":[
            {"MX Master 3S":{"device_address":"mouse","device_vendorID":"0x046D","device_productID":"0xB034"}}
        ]}]}"#).unwrap();
        let mouse = r#"<plist version="1.0"><dict>
            <key>Name</key><string>MX Master 3S</string>
            <key>Transport Type</key><string>Bluetooth LE</string>
            <key>Vendor ID</key><integer>1133</integer><key>Product ID</key><integer>45108</integer>
            <key>Current Capacity</key><integer>40</integer><key>Max Capacity</key><integer>100</integer>
        </dict></plist>"#;
        bt.fill_batteries(mouse.repeat(2).as_bytes());
        assert_eq!(bt.devices[0].battery, None);
        let other = mouse.replace("45108", "45109");
        bt.fill_batteries(format!("{other}\n{mouse}").as_bytes());
        assert_eq!(bt.devices[0].battery, Some(40));
        bt.devices[0].battery = Some(0);
        bt.fill_batteries(mouse.as_bytes());
        assert_eq!(bt.devices[0].battery, Some(0));
        bt.devices[0].battery = None;
        bt.devices[0].connected = false;
        bt.fill_batteries(mouse.as_bytes());
        assert_eq!(bt.devices[0].battery, None);
    }

    #[test]
    fn radio_measurements_preserve_missing_values_and_loss() {
        let bt = bluetooth_json(br#"{"SPBluetoothDataType":[{
          "controller_properties":{"controller_state":"attrib_on"},
          "device_connected":[{"MX Master 3S":{"device_address":"mouse","device_batteryLevel":"105%"}}],
          "device_not_connected":[
            {"AirPods Pro":{"device_address":"pods","device_batteryLevelLeft":"0%","device_batteryLevelRight":"83%","device_batteryLevelCase":55}},
            {"Old mouse name":{"device_address":"mouse","device_batteryLevel":"20%"}}
          ]}]}"#).unwrap();
        assert_eq!(bt.powered, Some(true));
        assert_eq!(bt.devices.len(), 2);
        assert!(!bt.devices[0].connected);
        assert_eq!(
            (bt.devices[0].left, bt.devices[0].right, bt.devices[0].case),
            (Some(0), Some(83), Some(55))
        );
        assert!(bt.devices[1].connected);
        assert_eq!(bt.devices[1].battery, None);
        let mut latency = Latency::default();
        assert_eq!(latency.stats().loss, None);
        for (i, ms) in [Some(10.), Some(14.), None, Some(30.)]
            .into_iter()
            .enumerate()
        {
            latency.push(Ping {
                at: i as f64,
                ms,
                loaded: false,
            });
        }
        let stats = latency.stats();
        assert_eq!(
            (stats.mean, stats.jitter, stats.loss),
            (Some(18.), Some(4.), Some(25.))
        );
        let speed = speed_json(br#"{"dl_throughput":120000000,"ul_throughput":0,"base_rtt":14.5}"#)
            .unwrap();
        assert_eq!(
            (speed.down, speed.up, speed.idle_ms, speed.responsiveness),
            (Some(120.), Some(0.), Some(14.5), None)
        );
        assert!(speed_json(br#"{"error":"offline"}"#).is_err());
        assert!(speed_json(b"{}").is_err());
    }
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Display {
    pub id: u32,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub scale: f64,
    pub builtin: bool,
    pub notch: Option<(f64, f64)>,
    pub main: bool,
    pub rotation: f64,
    pub mirrored: bool,
    pub mm_width: f64,
    pub mm_height: f64,
    pub refresh: Option<f64>,
    pub max_refresh: u32,
    pub brightness: Option<f32>,
    pub color_space: String,
    pub edr: f64,
    pub vendor: Option<u32>,
    pub product: Option<u32>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub devices: Vec<AudioDevice>,
    pub sources: Vec<AudioSource>,
    pub apps: Vec<super::mixer::Source>,
}
impl Sound {
    pub fn output(&self) -> Option<&AudioDevice> {
        self.devices.iter().find(|d| d.default_output)
    }
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AudioDevice {
    pub id: u32,
    pub uid: String,
    pub name: String,
    pub inputs: u32,
    pub outputs: u32,
    pub default_input: bool,
    pub default_output: bool,
    pub can_volume: bool,
    pub can_mute: bool,
    pub manufacturer: Option<String>,
    pub sample_rate: Option<f64>,
    pub output_latency_ms: Option<f64>,
    pub volume: Option<f32>,
    pub muted: Option<bool>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct AudioSource {
    pub pid: u32,
    pub bundle: String,
    pub name: String,
}
#[derive(Clone, Debug)]
pub struct Ping {
    pub at: f64,
    pub ms: Option<f64>,
    pub loaded: bool,
}
#[derive(Default, Debug)]
pub struct Latency {
    pub samples: VecDeque<Ping>,
}
#[derive(Default, Debug)]
pub struct LatencyStats {
    pub mean: Option<f64>,
    pub jitter: Option<f64>,
    pub loss: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub received: usize,
}
impl Latency {
    pub fn push(&mut self, value: Ping) {
        self.samples.push_back(value);
        while self.samples.len() > 120 {
            self.samples.pop_front();
        }
    }
    pub fn loss(&self) -> Option<f64> {
        let count = self.samples.len();
        (count > 0).then(|| {
            let lost = self
                .samples
                .iter()
                .filter(|p| !p.ms.is_some_and(|ms| ms.is_finite() && ms >= 0.))
                .count();
            100. * lost as f64 / count as f64
        })
    }
    pub fn stats(&self) -> LatencyStats {
        let values: Vec<_> = self
            .samples
            .iter()
            .filter_map(|p| p.ms)
            .filter(|v| v.is_finite() && *v >= 0.)
            .collect();
        let differences: Vec<_> = self
            .samples
            .iter()
            .zip(self.samples.iter().skip(1))
            .filter_map(|(a, b)| Some((b.ms? - a.ms?).abs()))
            .collect();
        LatencyStats {
            mean: (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64),
            jitter: (!differences.is_empty())
                .then(|| differences.iter().sum::<f64>() / differences.len() as f64),
            loss: self.loss(),
            min: values.iter().copied().reduce(f64::min),
            max: values.iter().copied().reduce(f64::max),
            received: values.len(),
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct SpeedResult {
    pub down: Option<f64>,
    pub up: Option<f64>,
    pub idle_ms: Option<f64>,
    pub responsiveness: Option<f64>,
    pub interface: Option<String>,
}
pub fn speed_json(bytes: &[u8]) -> Result<SpeedResult, String> {
    let v: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("Speed test output: {e}"))?;
    if let Some(error) = v
        .get("error")
        .filter(|v| !v.is_null() && v.as_str() != Some(""))
    {
        return Err(format!("Speed test: {error}"));
    }
    let number = |key: &str| v[key].as_f64().filter(|n| n.is_finite() && *n >= 0.);
    let result = SpeedResult {
        down: number("dl_throughput").map(|n| n / 1e6),
        up: number("ul_throughput").map(|n| n / 1e6),
        idle_ms: number("base_rtt"),
        responsiveness: number("responsiveness"),
        interface: v["interface_name"].as_str().map(str::to_owned),
    };
    if result.down.is_none() && result.up.is_none() {
        return Err("No throughput measured; check the connection and retry".into());
    }
    Ok(result)
}
