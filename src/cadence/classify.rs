//! Sorting parts into category libraries, the way hand-built Cadence libraries are
//! usually organised: one `.olb` per function (`LIB_Passive_R`, `LIB_IC_Power`, ...)
//! and STEP models in KiCad-style package folders (`Resistor_SMD`,
//! `Package_TO_SOT_SMD`, ...).
//!
//! The LCSC catalogue category decides when it is known; otherwise the reference
//! prefix, the pin names and the title do. Pin electrical types of ICs are derived
//! from pin names, because EasyEDA data leaves them unset.

use crate::kicad::{KiPin, KiSymbol, PinType};

/// Symbol library categories (the `{category}` placeholder).
pub const CATEGORIES: [&str; 11] = [
    "Passive_R",
    "Passive_C",
    "Passive_L",
    "Discrete",
    "Opto_Display",
    "IC_Power",
    "IC_MCU_Logic",
    "IC_Analog",
    "Connector",
    "Frequency",
    "Mechanical",
];

/// STEP model folders (the `{model_category}` placeholder).
pub const MODEL_CATEGORIES: [&str; 23] = [
    "Resistor_SMD",
    "Resistor_THT",
    "Capacitor_SMD",
    "Capacitor_THT",
    "Capacitor_Tantalum_SMD",
    "Inductor_SMD",
    "Inductor_THT",
    "Diode_SMD",
    "Diode_THT",
    "LED_SMD",
    "LED_THT",
    "OptoDevice",
    "Package_TO_SOT_SMD",
    "Package_TO_SOT_THT",
    "Package_SO",
    "Package_QFP",
    "Package_DFN_QFN",
    "Package_BGA",
    "Package_DIP",
    "Crystal",
    "Button_Switch_SMD",
    "Connector",
    "MountingEquipment",
];

/// Kinds of part for a symbol library split into numbered category libraries
/// (`01_Resistors.olb`, `07_ICs.olb` ...); see [`PartClass::group`].
pub const LIBRARY_GROUPS: [&str; 13] = [
    "resistor",
    "capacitor",
    "inductor",
    "diode",
    "led",
    "transistor",
    "ic",
    "crystal",
    "connector",
    "switch",
    "power",
    "audio",
    "mechanical",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartClass {
    /// Symbol library category, one of [`CATEGORIES`].
    pub category: &'static str,
    /// STEP folder, one of [`MODEL_CATEGORIES`].
    pub model_category: &'static str,
    /// Kind of part, one of [`LIBRARY_GROUPS`]: picks the numbered category
    /// library (`04_Diodes.olb`) a part goes to. Finer than `category`, which
    /// keeps diodes and transistors, or switches and connectors, together.
    pub group: &'static str,
    /// Reference prefix to use (`R`, `C`, `U`, `LED`, ...).
    pub prefix: String,
    /// True when the decision came from the LCSC catalogue.
    pub from_catalog: bool,
}

impl PartClass {
    pub fn is_ic(&self) -> bool {
        self.category.starts_with("IC_")
    }

    pub fn is_two_terminal_passive(&self) -> bool {
        matches!(self.category, "Passive_R" | "Passive_C" | "Passive_L")
    }
}

/// What the classifier looks at.
pub struct PartFacts<'a> {
    pub prefix: &'a str,
    pub title: &'a str,
    pub package: &'a str,
    pub description: &'a str,
    pub pin_names: Vec<&'a str>,
    pub lcsc_category: Option<&'a str>,
}

pub fn classify(facts: &PartFacts) -> PartClass {
    let catalog = facts.lcsc_category.and_then(category_from_catalog);
    let from_catalog = catalog.is_some();
    let category = catalog.unwrap_or_else(|| category_from_prefix(facts));
    let model_category = model_category(category, facts);
    PartClass {
        category,
        model_category,
        group: library_group(category, model_category, facts),
        prefix: prefix_for(category, facts),
        from_catalog,
    }
}

fn category_from_catalog(category: &str) -> Option<&'static str> {
    let c = category.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| c.contains(w));
    Some(if has(&["led driver", "display driver"]) {
        // Driver ICs listed under optoelectronics.
        "IC_Power"
    } else if has(&["reed switch"]) {
        // Listed under sensors, but a switch with two leads (C3715769).
        "Connector"
    } else if has(&["resistor", "potentiometer", "varistor", "thermistor"]) {
        "Passive_R"
    } else if has(&["capacitor"]) {
        "Passive_C"
    } else if has(&["inductor", "ferrite", "bead", "choke", "coil"]) {
        "Passive_L"
    } else if has(&["optoelectronic", "led", "display", "optocoupler", "photo"]) {
        "Opto_Display"
    } else if has(&[
        "power management",
        "pmic",
        "voltage regulator",
        "battery management",
    ]) {
        "IC_Power"
    } else if has(&[
        "amplifier",
        "comparator",
        "data converter",
        "analog",
        "audio",
        "sensor",
    ]) {
        "IC_Analog"
    } else if has(&[
        "processor",
        "microcontroller",
        "logic",
        "memory",
        "interface",
        "fpga",
        "clock",
        "rf transceiver",
    ]) {
        "IC_MCU_Logic"
    } else if has(&[
        "diode",
        "transistor",
        "thyristor",
        "mosfet",
        "circuit protection",
        "fuse",
        "tvs",
    ]) {
        "Discrete"
    } else if has(&["crystal", "oscillator", "resonator"]) {
        "Frequency"
    } else if has(&[
        "connector",
        "switch",
        "battery",
        "header",
        "terminal",
        "relay",
        "buzzer",
    ]) {
        "Connector"
    } else if has(&["mechanical", "hardware", "screw", "standoff"]) {
        "Mechanical"
    } else {
        return None;
    })
}

/// Kind of part for numbered category libraries. The LCSC catalogue decides where
/// it says more than `category` does (audio parts, switches, fuses); otherwise the
/// reference prefix, the package and the title.
fn library_group(category: &str, model_category: &str, facts: &PartFacts) -> &'static str {
    let catalog = facts.lcsc_category.unwrap_or_default().to_ascii_lowercase();
    let prefix = bare_prefix(facts.prefix);
    let package = facts.package.to_ascii_uppercase();
    let title = format!("{} {}", facts.title, facts.description).to_ascii_uppercase();
    let catalog_has = |words: &[&str]| words.iter().any(|w| catalog.contains(w));
    let package_starts = |words: &[&str]| words.iter().any(|w| package.starts_with(w));
    let text_has = |words: &[&str]| {
        words
            .iter()
            .any(|w| package.contains(w) || title.contains(w))
    };
    match category {
        "Passive_R" => return "resistor",
        "Passive_C" => return "capacitor",
        "Passive_L" => return "inductor",
        _ => {}
    }
    // Microphones, buzzers and speakers: catalogued under audio products or
    // sensors, tagged "MK?", "BUZ?", "LS?" or "U?".
    if catalog_has(&[
        "microphone",
        "buzzer",
        "speaker",
        "sounder",
        "audio products",
    ]) || matches!(prefix.as_str(), "MK" | "MIC" | "LS" | "BZ" | "BUZ" | "SPK")
        || package_starts(&["MIC-", "MIC_", "BUZ", "SPK", "SPEAKER"])
        || text_has(&["MICROPHONE", "BUZZER", "SPEAKER"])
    {
        return "audio";
    }
    // Switches and relays; not load or analog switch ICs (catalogued under power
    // management or interface, packaged like any IC).
    let catalog_switch = catalog.starts_with("switch")
        || catalog.starts_with("relay")
        || catalog_has(&["reed switch", "tactile", "vibration switch", "tilt switch"]);
    if catalog_switch
        || ((catalog.is_empty() || category == "Connector")
            && (matches!(prefix.as_str(), "SW" | "S" | "K" | "KEY" | "RL" | "RLY")
                || model_category == "Button_Switch_SMD"
                || package_starts(&["SW-", "SW_", "KEY", "RELAY", "BUTTON", "TS-"])
                || text_has(&["RELAY", "TACT", "BUTTON", "VIBRATION-SW", "TILT-SW"])))
    {
        return "switch";
    }
    // Fuses and batteries (not battery-management ICs).
    if catalog_has(&["fuse"])
        || catalog.starts_with("batter")
        || matches!(prefix.as_str(), "F" | "FU" | "FUSE" | "PTC" | "BT" | "BAT")
        || package_starts(&["FUSE", "BAT-", "BATTERY"])
    {
        return "power";
    }
    match category {
        "Opto_Display" => "led",
        "Frequency" => "crystal",
        "Connector" => "connector",
        "Mechanical" => "mechanical",
        "Discrete" => {
            if matches!(prefix.as_str(), "D" | "ZD" | "TVS" | "ESD")
                || model_category.starts_with("Diode")
                || catalog_has(&["diode", "tvs", "esd"])
            {
                "diode"
            } else {
                "transistor"
            }
        }
        _ => "ic",
    }
}

/// `R?` / `U12` -> `R` / `U`.
fn bare_prefix(prefix: &str) -> String {
    prefix
        .trim()
        .trim_end_matches(|c: char| c == '?' || c.is_ascii_digit())
        .to_ascii_uppercase()
}

fn category_from_prefix(facts: &PartFacts) -> &'static str {
    let prefix = bare_prefix(facts.prefix);
    // EasyEDA prefixes are occasionally wrong (an IC tagged "R?"): a part with named,
    // non-numeric pins is an IC whatever its prefix says.
    let named_pins = facts.pin_names.len() > 2
        && facts
            .pin_names
            .iter()
            .any(|name| name.chars().any(|c| c.is_ascii_alphabetic()));
    match prefix.as_str() {
        "R" | "RN" | "RP" | "VR" | "RV" | "RT" if !named_pins => "Passive_R",
        "C" | "CE" | "CT" | "EC" if !named_pins => "Passive_C",
        "L" | "FB" | "FL" if !named_pins => "Passive_L",
        "D" | "ZD" | "TVS" | "Q" | "T" | "F" | "FUSE" => "Discrete",
        "LED" | "DS" | "LD" => "Opto_Display",
        "Y" | "X" | "OSC" => "Frequency",
        "J" | "CN" | "P" | "SW" | "K" | "KEY" | "S" | "BT" | "USB" | "H" | "BUZ" | "BZ" | "LS" => {
            "Connector"
        }
        "MH" | "TP" | "MK" | "FID" | "M" => "Mechanical",
        _ => ic_category(facts),
    }
}

fn ic_category(facts: &PartFacts) -> &'static str {
    let title = format!("{} {}", facts.title, facts.description).to_ascii_uppercase();
    // Relays and buzzers carry "U?" or "K?" in EasyEDA; they are electromechanical
    // parts, kept with switches and connectors.
    let package = facts.package.to_ascii_uppercase();
    if package.contains("RELAY") || title.contains("RELAY") || package.starts_with("BUZ") {
        return "Connector";
    }
    // Opto-couplers drawn with a "U" prefix.
    if [
        "PC817",
        "PC357",
        "EL817",
        "EL357",
        "LTV-",
        "TLP",
        "OPTOCOUPLER",
        "PHOTOCOUPLER",
    ]
    .iter()
    .any(|w| title.contains(w))
    {
        return "Opto_Display";
    }
    let pins: Vec<String> = facts
        .pin_names
        .iter()
        .map(|p| p.to_ascii_uppercase())
        .collect();
    let pin = |names: &[&str]| pins.iter().any(|p| names.contains(&p.as_str()));
    let title_has = |words: &[&str]| words.iter().any(|w| title.contains(w));
    if title_has(&[
        "LDO",
        "DC-DC",
        "DCDC",
        "REGULATOR",
        "CHARGER",
        "CHARGE",
        "BATTERY",
        "4054",
        "4056",
        "DW01",
        "DW02",
        "8205",
        "1117",
        "PMIC",
        "BUCK",
        "BOOST",
    ]) || pin(&["BAT", "CHRG", "STDBY", "PROG", "VM", "LX", "SW", "OD", "OC"])
    {
        "IC_Power"
    } else if title_has(&["OPA", "LM358", "LMV", "AMP", "COMPARATOR", "ADC", "DAC"])
        || pin(&["IN+", "IN-", "+IN", "-IN", "INA+", "INA-"])
    {
        "IC_Analog"
    } else {
        "IC_MCU_Logic"
    }
}

fn prefix_for(category: &str, facts: &PartFacts) -> String {
    let given = bare_prefix(facts.prefix);
    match category {
        c if c.starts_with("IC_") => "U".to_string(),
        "Passive_R" if !given.starts_with('R') && given != "VR" => "R".to_string(),
        "Passive_C" if !given.starts_with('C') && given != "EC" => "C".to_string(),
        "Opto_Display" if given.is_empty() || given == "D" => "LED".to_string(),
        _ if given.is_empty() => "U".to_string(),
        _ => given,
    }
}

fn model_category(category: &str, facts: &PartFacts) -> &'static str {
    let pkg = format!("{} {}", facts.package, facts.title).to_ascii_uppercase();
    let has = |words: &[&str]| words.iter().any(|w| pkg.contains(w));
    let tht = has(&[
        "-TH", "TH_", "AXIAL", "RADIAL", "DIP", "TO-92", "TO-220", "TO-247",
    ]);
    match category {
        "Passive_R" => {
            if tht {
                "Resistor_THT"
            } else {
                "Resistor_SMD"
            }
        }
        "Passive_C" if has(&["TANT", "CASE-", "TAJ", "TAC"]) => "Capacitor_Tantalum_SMD",
        "Passive_C" => {
            if tht {
                "Capacitor_THT"
            } else {
                "Capacitor_SMD"
            }
        }
        "Passive_L" => {
            if tht {
                "Inductor_THT"
            } else {
                "Inductor_SMD"
            }
        }
        "Opto_Display" if has(&["LED"]) || bare_prefix(facts.prefix) == "LED" => {
            if tht {
                "LED_THT"
            } else {
                "LED_SMD"
            }
        }
        "Opto_Display" => "OptoDevice",
        "Frequency" => "Crystal",
        "Connector" if has(&["SW", "KEY", "BUTTON", "TS-"]) => "Button_Switch_SMD",
        "Connector" => "Connector",
        "Mechanical" => "MountingEquipment",
        _ => package_category(&pkg, tht),
    }
}

fn package_category(pkg: &str, tht: bool) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|w| pkg.contains(w));
    if has(&["SOD", "SMA", "SMB", "SMC", "MELF", "DO-2", "SMF"]) && !tht {
        "Diode_SMD"
    } else if has(&["DO-41", "DO-35", "DO-15", "DO-201"]) {
        "Diode_THT"
    } else if has(&["BGA", "WLCSP", "CSP-"]) {
        "Package_BGA"
    } else if has(&["QFN", "DFN", "LGA", "SON"]) {
        "Package_DFN_QFN"
    } else if has(&["QFP"]) {
        "Package_QFP"
    } else if has(&["DIP"]) {
        "Package_DIP"
    } else if has(&["SOP", "SOIC", "SO-", "SSOP", "MSOP"]) {
        "Package_SO"
    } else if tht {
        "Package_TO_SOT_THT"
    } else {
        "Package_TO_SOT_SMD"
    }
}

/// Give IC pins electrical types from their names (EasyEDA data leaves them unset):
/// supplies and grounds `Power`, port pins `Bidirectional`, known inputs `Input`,
/// known outputs `Output`, open-drain status pins `OpenCollector`; anything else stays
/// `Passive`.
pub fn assign_ic_pin_types(symbol: &mut KiSymbol) {
    for pin in symbol.pins.iter_mut() {
        refine_pin(pin);
    }
    for unit in symbol.units.iter_mut() {
        for pin in unit.pins.iter_mut() {
            refine_pin(pin);
        }
    }
}

fn refine_pin(pin: &mut KiPin) {
    if !matches!(pin.pin_type, PinType::Passive | PinType::Unspecified) {
        return;
    }
    pin.pin_type = pin_type_for_name(&pin.name);
}

pub fn pin_type_for_name(name: &str) -> PinType {
    let n = name.trim().to_ascii_uppercase();
    // "/CS", "~RESET", "CS#": active-low marks are not part of the function name.
    let n = n
        .trim_start_matches(['/', '~', '!'])
        .trim_end_matches(['#', '*'])
        .to_string();
    let first = n.split(['/', ' ']).next().unwrap_or("");
    // "1OUT", "2IN-": channel number in front of the function.
    let base = match first.trim_start_matches(|c: char| c.is_ascii_digit()) {
        rest if !rest.is_empty()
            && rest.len() < first.len()
            && rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '+' || c == '-') =>
        {
            rest.to_string()
        }
        _ => first.to_string(),
    };
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| base.starts_with(p));
    let is = |names: &[&str]| names.contains(&base.as_str());
    let digits_after = |p: &str| {
        base.strip_prefix(p).is_some_and(|rest| {
            !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c == '_')
        })
    };

    let power = is(&[
        "VCC", "VDD", "VSS", "VEE", "VIN", "VBAT", "BAT", "BAT+", "BAT-", "GND", "AGND", "DGND",
        "PGND", "SGND", "AVDD", "DVDD", "AVSS", "DVSS", "VDDA", "VSSA", "VDDIO", "VCCIO", "VBUS",
        "VPP", "V+", "V-", "VS", "VS+", "VS-", "EP", "EPAD", "PAD", "VCORE", "VDDCORE", "VCAP",
    ]) || ["VCC", "VDD", "VSS", "GND", "VEE"].iter().any(|p| digits_after(p))
        // IOVDD, USB_VDD, ADC_AVDD, VDDA, VCCQ...
        || base.ends_with("VDD")
        || base.ends_with("VCC")
        || base.starts_with("VDD")
        || base.starts_with("VCC")
        || is(&["GROUND", "COMMON", "VSS"])
        // Supply rails named by voltage: 3V3, 5V, 1V8, 12V.
        || (first.chars().next().is_some_and(|c| c.is_ascii_digit())
            && first.contains('V')
            && first.chars().all(|c| c.is_ascii_digit() || c == 'V' || c == '.'))
        || base.starts_with("VDD_")
        || base.starts_with("VSS_")
        || base.starts_with("GND_");
    if power {
        return PinType::PowerIn;
    }
    if is(&["NC", "N/C", "DNC", "NU"]) {
        return PinType::Passive;
    }
    let gpio = (base.len() >= 3
        && base.starts_with('P')
        && base.as_bytes()[1].is_ascii_alphabetic()
        && base.as_bytes()[2].is_ascii_digit())
        || starts(&["GPIO", "IO"])
        || is(&[
            "SDA", "SDIO", "DIO", "SWDIO", "D+", "D-", "DP", "DM", "USB_DP", "USB_DM",
        ]);
    if gpio {
        return PinType::Bidirectional;
    }
    if is(&[
        "CHRG", "STDBY", "PG", "PGOOD", "PWRGD", "FLT", "FAULT", "ALERT", "INT", "IRQ", "NINT",
        "DIS", "DISCH",
    ]) {
        return PinType::OpenCollector;
    }
    if is(&[
        "OUT", "VOUT", "DOUT", "SDO", "MISO", "TX", "TXD", "LX", "SW", "OD", "OC", "XOUT", "DO",
        "SO", "OSC_OUT", "CLKOUT", "PWM", "DRV", "GATE",
    ]) || starts(&["OUT", "TXD"])
    {
        return PinType::Output;
    }
    if is(&[
        "EN", "CE", "NRST", "RST", "RESET", "NRESET", "BOOT", "BOOT0", "BOOT1", "CS", "NCS", "SCK",
        "SCLK", "SCL", "MOSI", "SDI", "DIN", "RX", "RXD", "CLK", "CLKIN", "XIN", "OSC_IN", "DI",
        "SI", "SHDN", "TRIG", "SET", "ADJ", "PROG", "ISET", "RSET", "FB", "SENSE", "VM", "CSN",
        "WP", "HOLD", "MODE", "IN", "IN+", "IN-", "+IN", "-IN", "VREF", "REF", "OE", "WE", "RD",
        "WR", "LE", "DIR", "TH", "THR", "THRES", "THRESH", "CV", "CONT", "INPUT",
    ]) || starts(&["IN", "RXD"])
    {
        return PinType::Input;
    }
    PinType::Passive
}

/// Capture/Allegro-safe value text: `10kΩ` -> `10k`, `47Ω` -> `47R`, `4.7uF` stays.
/// The value a two-terminal passive's symbol shows: the LCSC value when it is a
/// quantity in the part's own unit (ohms, farads, henries; a ferrite bead's
/// impedance in ohms), otherwise the part title — a varistor, for one, lists its
/// capacitance ("190pF@1kHz") as its value.
pub fn passive_value(category: &str, value: &str, title: &str) -> String {
    let value = value.trim();
    let fits = match category {
        "Passive_R" => is_resistance(value),
        "Passive_C" => has_quantity(value, 'F'),
        "Passive_L" => has_quantity(value, 'H') || has_quantity(value, 'Ω') || has_ohm_word(value),
        _ => false,
    };
    if fits && !value.is_empty() {
        normalize_value(value)
    } else {
        title.to_string()
    }
}

fn has_ohm_word(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("ohm")
        && lower.split("ohm").next().is_some_and(|n| {
            n.trim_end()
                .ends_with(|c: char| c.is_ascii_digit() || "kKmM".contains(c))
        })
}

fn is_resistance(value: &str) -> bool {
    if has_quantity(value, 'Ω') || has_ohm_word(value) {
        return true;
    }
    // RKM codes: 100, 10k, 4R7, 2M2, 0R.
    let mut letters = 0;
    let mut digits = 0;
    for c in value.chars() {
        match c {
            '0'..='9' => digits += 1,
            '.' => {}
            'R' | 'r' | 'K' | 'k' | 'M' | 'm' => letters += 1,
            _ => return false,
        }
    }
    digits > 0 && letters <= 1
}

/// `value` holds a number followed by `unit` (with an optional SI prefix), e.g.
/// "4.7uF", "10 nF", "22µH" — not "Hz".
fn has_quantity(value: &str, unit: char) -> bool {
    let chars: Vec<char> = value.chars().collect();
    (0..chars.len()).any(|i| {
        if chars[i] != unit {
            return false;
        }
        if chars.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic()) {
            return false;
        }
        let mut j = i;
        if j > 0 && "pnuµμmkKMG".contains(chars[j - 1]) {
            j -= 1;
        }
        while j > 0 && chars[j - 1] == ' ' {
            j -= 1;
        }
        j > 0 && chars[j - 1].is_ascii_digit()
    })
}

pub fn normalize_value(value: &str) -> String {
    let v = value.trim().replace(['µ', 'μ'], "u");
    if let Some(stripped) = v.strip_suffix('Ω').or_else(|| v.strip_suffix("ohm")) {
        let stripped = stripped.trim();
        if stripped.chars().last().is_some_and(|c| c.is_ascii_digit()) {
            return format!("{stripped}R");
        }
        return stripped.to_string();
    }
    v.chars()
        .filter(|c| c.is_ascii())
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reed_switches_are_switches_not_sensors() {
        assert_eq!(
            category_from_catalog("Sensors/Magnetic Sensors/Reed Switches"),
            Some("Connector")
        );
        assert_eq!(category_from_catalog("Hall Sensors"), Some("IC_Analog"));
    }

    #[test]
    fn pin_names_give_ipc_2612_sides() {
        for name in [
            "IOVDD", "USB_VDD", "ADC_AVDD", "3V3", "5V", "VDDA", "VCCQ", "DVDD",
        ] {
            assert_eq!(pin_type_for_name(name), PinType::PowerIn, "{name}");
        }
        for name in ["DO", "SO", "SDO"] {
            assert_eq!(pin_type_for_name(name), PinType::Output, "{name}");
        }
        for name in ["DI", "SI", "CS#", "/CS", "~RESET"] {
            assert_eq!(pin_type_for_name(name), PinType::Input, "{name}");
        }
        assert_eq!(pin_type_for_name("1OUT"), PinType::Output);
        for name in ["VDD3P3", "VDD3P3_RTC", "VCCIO_2", "Ground"] {
            assert_eq!(pin_type_for_name(name), PinType::PowerIn, "{name}");
        }
        for name in ["OE#", "THRES", "DIR"] {
            assert_eq!(pin_type_for_name(name), PinType::Input, "{name}");
        }
        assert_eq!(pin_type_for_name("IO2"), PinType::Bidirectional);
    }

    #[test]
    fn electromechanical_and_opto_parts_without_a_catalogue_category() {
        let buzzer = facts(
            "BUZ?",
            "SEA-12085-16",
            "BUZ-TH_BD12.0-P6.50-D0.6_SEA-1285F",
            vec!["+", "-"],
            None,
        );
        assert_eq!(classify(&buzzer).category, "Connector");
        let opto = facts(
            "U?",
            "PC817X2CSP9F",
            "SMD-4_L4.6-W6.5-P2.54-LS10.2-TL",
            vec!["1", "2", "3", "4"],
            None,
        );
        assert_eq!(classify(&opto).category, "Opto_Display");
        let driver = facts(
            "U?",
            "LM3643YFFR",
            "DSBGA-12",
            vec!["IN", "SW"],
            Some("Optoelectronics/LED Drivers"),
        );
        assert_eq!(classify(&driver).category, "IC_Power");
    }

    #[test]
    fn relays_are_not_ics() {
        let relay = facts(
            "U?",
            "SRD-05VDC-SL-C",
            "RELAY-TH_SRD-XXVDC-XL-C",
            vec!["1", "2", "3", "4", "5"],
            None,
        );
        assert_eq!(classify(&relay).category, "Connector");
        let catalogued = facts(
            "K?",
            "HF46F",
            "RELAY-TH_HF46F",
            vec!["1", "2", "3", "4"],
            Some("Relays/Signal Relays"),
        );
        assert_eq!(classify(&catalogued).category, "Connector");
    }

    #[test]
    fn library_groups_split_discretes_and_find_audio_parts() {
        let group = |prefix, title, package, pins, cat| {
            classify(&facts(prefix, title, package, pins, cat)).group
        };
        assert_eq!(
            group("R?", "0603WAF1002T5E", "R0603", vec!["1", "2"], None),
            "resistor"
        );
        assert_eq!(
            group(
                "D?",
                "BAT54WS",
                "SOD-323_L1.7-W1.3-LS2.6-RD",
                vec!["1", "2"],
                Some("Diodes/Schottky Diodes")
            ),
            "diode"
        );
        // LCSC files TVS diodes under transistors/thyristors.
        assert_eq!(
            group(
                "D?",
                "ESD5Z5.0",
                "SOD-523",
                vec!["1", "2"],
                Some("Transistors/Thyristors/TVS Diodes")
            ),
            "diode"
        );
        assert_eq!(
            group(
                "Q?",
                "2N7002",
                "SOT-23-3_L2.9-W1.3-P1.90-LS2.4-BR",
                vec!["G", "S", "D"],
                Some("Transistors/Thyristors/Single FETs, MOSFETs")
            ),
            "transistor"
        );
        assert_eq!(
            group(
                "U?",
                "GMI4013S-2C40DB",
                "MIC-SMD_BD4.0_B4013AM423-008",
                vec!["1", "2"],
                None
            ),
            "audio"
        );
        assert_eq!(
            group(
                "U?",
                "GMI4013S-2C40DB",
                "MIC-SMD_BD4.0_B4013AM423-008",
                vec!["1", "2"],
                Some("Sensors/Microphones")
            ),
            "audio"
        );
        assert_eq!(
            group(
                "BUZ?",
                "SEA-12085-16",
                "BUZ-TH_BD12.0-P6.50-D0.6_SEA-1285F",
                vec!["+", "-"],
                None
            ),
            "audio"
        );
        assert_eq!(
            group(
                "SW?",
                "TS-1187A-B-A-B",
                "SW-SMD_4P-L5.1-W5.1-P3.70-LS6.5-TL",
                vec!["1", "2", "3", "4"],
                Some("Switches/Tactile Switches")
            ),
            "switch"
        );
        assert_eq!(
            group(
                "K?",
                "HF46F",
                "RELAY-TH_HF46F",
                vec!["1", "2", "3", "4"],
                Some("Relays/Signal Relays")
            ),
            "switch"
        );
        // A load switch is an IC.
        assert_eq!(
            group(
                "U?",
                "TPS22917",
                "SOT-23-6",
                vec!["VIN", "VOUT", "ON", "GND", "QOD", "CT"],
                Some("Power Management (PMIC)/Power Distribution Switches")
            ),
            "ic"
        );
        assert_eq!(
            group(
                "U?",
                "TYPE-C 6PIN",
                "USB-SMD_TYPE-C-6PIN",
                vec!["VBUS", "GND", "CC1", "CC2"],
                Some("Connectors/USB Connectors")
            ),
            "connector"
        );
        // Micro-USB, not a microphone.
        assert_eq!(
            group(
                "USB?",
                "MICRO-USB 5S",
                "MICRO-USB-SMD_5P-P0.65-H-F",
                vec!["VBUS", "D-", "D+", "ID", "GND"],
                Some("Connectors/USB Connectors")
            ),
            "connector"
        );
        assert_eq!(
            group(
                "F?",
                "SMD1206P050TF",
                "F1206",
                vec!["1", "2"],
                Some("Circuit Protection/PTC Resettable Fuses")
            ),
            "power"
        );
        assert_eq!(
            group(
                "U?",
                "LTH7R/4054",
                "SOT-23-5_L2.9-W1.6-P0.95-LS2.8-BR",
                vec!["CHRG", "GND", "BAT", "VCC", "PROG"],
                Some("Power Management (PMIC)/Battery Management")
            ),
            "ic"
        );
        assert_eq!(
            group(
                "LED?",
                "NCD0603R1",
                "LED0603-RD",
                vec!["1", "2"],
                Some("Optoelectronics/LED Indication - Discrete")
            ),
            "led"
        );
        assert_eq!(
            group(
                "Y?",
                "X322512MSB4SI",
                "CRYSTAL-SMD_4P-L3.2-W2.5",
                vec!["1", "2", "3", "4"],
                None
            ),
            "crystal"
        );
    }

    #[test]
    fn passive_values_keep_their_own_unit_only() {
        assert_eq!(
            passive_value("Passive_R", "190pF@1kHz", "10D471K"),
            "10D471K"
        );
        assert_eq!(passive_value("Passive_R", "10kΩ", "0402WGF1002TCE"), "10k");
        assert_eq!(passive_value("Passive_R", "4R7", "X"), "4R7");
        assert_eq!(passive_value("Passive_C", "4.7uF", "CL10"), "4.7uF");
        assert_eq!(passive_value("Passive_C", "50V", "CL10"), "CL10");
        assert_eq!(
            passive_value("Passive_L", "4.7µH", "SRG0420-4R7-M"),
            "4.7uH"
        );
        assert_eq!(
            passive_value("Passive_L", "600Ω@100MHz", "BLM18"),
            "600@100MHz"
        );
        assert_eq!(passive_value("Passive_L", "100kHz", "X"), "X");
    }

    fn facts<'a>(
        prefix: &'a str,
        title: &'a str,
        package: &'a str,
        pins: Vec<&'a str>,
        cat: Option<&'a str>,
    ) -> PartFacts<'a> {
        PartFacts {
            prefix,
            title,
            package,
            description: "",
            pin_names: pins,
            lcsc_category: cat,
        }
    }

    #[test]
    fn classifies_the_led_controller_bom() {
        let cases = [
            (
                facts(
                    "U?",
                    "LTH7R/4054",
                    "SOT-23-5_L2.9-W1.6-P0.95-LS2.8-BR",
                    vec!["CHRG", "GND", "BAT", "VCC", "PROG"],
                    Some("Power Management (PMIC)/Battery Management"),
                ),
                "IC_Power",
                "Package_TO_SOT_SMD",
                "U",
            ),
            // LCSC tags DW02R with "R?" and has no catalogue page.
            (
                facts(
                    "R?",
                    "DW02R",
                    "SOT-23-5_L2.9-W1.6-P0.95-LS2.8-BL",
                    vec!["NC", "GND", "VDD", "VM", "VM"],
                    None,
                ),
                "IC_Power",
                "Package_TO_SOT_SMD",
                "U",
            ),
            (
                facts(
                    "Q?",
                    "SI2301_C727151",
                    "SOT-23-3_L2.9-W1.4-P1.91-LS2.6-BR",
                    vec!["G", "S", "D"],
                    Some("Transistors/Thyristors/Single FETs, MOSFETs"),
                ),
                "Discrete",
                "Package_TO_SOT_SMD",
                "Q",
            ),
            (
                facts(
                    "D?",
                    "ESD5Z5.0_C475685",
                    "SOD-523_L1.2-W0.8-LS1.6-RD",
                    vec!["C", "A"],
                    Some("Transistors/Thyristors/TVS Diodes"),
                ),
                "Discrete",
                "Diode_SMD",
                "D",
            ),
            (
                facts(
                    "D?",
                    "BAT54WS_C466657",
                    "SOD-323_L1.7-W1.3-LS2.6-RD-1",
                    vec!["1", "2"],
                    Some("Diodes/Single Diodes"),
                ),
                "Discrete",
                "Diode_SMD",
                "D",
            ),
            (
                facts(
                    "R?",
                    "0402WGF1002TCE",
                    "R0402",
                    vec!["1", "2"],
                    Some("Resistors/Chip Resistor - Surface Mount"),
                ),
                "Passive_R",
                "Resistor_SMD",
                "R",
            ),
            (
                facts(
                    "C?",
                    "CL10A475KO8NNNC",
                    "C0603",
                    vec!["1", "2"],
                    Some("Capacitors/Ceramic Capacitors"),
                ),
                "Passive_C",
                "Capacitor_SMD",
                "C",
            ),
            (
                facts(
                    "LED?",
                    "KT-0603R",
                    "LED-SMD_L1.6-W0.8-R-RD",
                    vec!["K", "A"],
                    Some("Optoelectronics/LED Indication - Discrete"),
                ),
                "Opto_Display",
                "LED_SMD",
                "LED",
            ),
            (
                facts(
                    "U?",
                    "STM32F103C8T6",
                    "LQFP-48_L7.0-W7.0-P0.50-LS9.0-BL",
                    vec!["VBAT", "PA0-WKUP"],
                    None,
                ),
                "IC_MCU_Logic",
                "Package_QFP",
                "U",
            ),
            (
                facts(
                    "U?",
                    "LM358DR2G",
                    "SOIC-8_L4.9-W3.9-P1.27-LS6.0-BL",
                    vec!["1OUT", "1IN-", "1IN+", "GND"],
                    None,
                ),
                "IC_Analog",
                "Package_SO",
                "U",
            ),
        ];
        for (f, category, model, prefix) in cases {
            let class = classify(&f);
            assert_eq!(
                (class.category, class.model_category, class.prefix.as_str()),
                (category, model, prefix),
                "{}",
                f.title
            );
        }
    }

    #[test]
    fn ic_pin_types_from_names() {
        use PinType::*;
        for (name, expected) in [
            ("VCC", PowerIn),
            ("GND", PowerIn),
            ("BAT", PowerIn),
            ("VDD_3", PowerIn),
            ("VSSA", PowerIn),
            ("PA0-WKUP", Bidirectional),
            ("PB12", Bidirectional),
            ("PC14-OSC32_IN", Bidirectional),
            ("CHRG", OpenCollector),
            ("PROG", Input),
            ("VM", Input),
            ("NRST", Input),
            ("BOOT0", Input),
            ("1OUT", Output),
            ("2IN-", Input),
            ("OUT", Output),
            ("NC", Passive),
            ("XYZ", Passive),
        ] {
            assert_eq!(pin_type_for_name(name), expected, "{name}");
        }
    }

    #[test]
    fn values_are_ascii() {
        assert_eq!(normalize_value("10kΩ"), "10k");
        assert_eq!(normalize_value("5.1kΩ"), "5.1k");
        assert_eq!(normalize_value("47Ω"), "47R");
        assert_eq!(normalize_value("4.7uF"), "4.7uF");
        assert_eq!(normalize_value("100nF"), "100nF");
        assert_eq!(normalize_value("10µF"), "10uF");
    }
}
