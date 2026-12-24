use serde_json::Value;

use super::easyeda_fallback::{FOOTPRINT_PREFIX, SYMBOL_PREFIX};
use crate::util::{nested_string, sanitize_filename};

#[derive(Debug, Clone)]
pub struct SearchItem {
    pub index: usize,
    pub display_title: String,
    pub title: String,
    pub manufacturer: String,
    pub model_uuid: Option<String>,
    pub raw: Value,
}

impl SearchItem {
    pub fn display_name(&self) -> &str {
        if !self.display_title.is_empty() {
            &self.display_title
        } else if !self.title.is_empty() {
            &self.title
        } else {
            "component"
        }
    }

    pub fn lcsc_id(&self) -> Option<String> {
        nested_string(&self.raw, &["product_code"])
            .filter(|value| !value.trim().is_empty())
            .or_else(|| nested_string(&self.raw, &["attributes", "Supplier Part"]))
            .filter(|value| !value.trim().is_empty())
    }

    pub fn choose_step_filename(&self) -> String {
        let base = nested_string(&self.raw, &["footprint", "display_title"])
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.display_name().to_string());
        format!("{}.step", sanitize_filename(&base))
    }

    pub fn choose_obj_basename(&self) -> String {
        sanitize_filename(if !self.title.is_empty() {
            &self.title
        } else {
            self.display_name()
        })
    }

    pub fn symbol_uuid(&self) -> Option<String> {
        self.resource_uuid("symbol", "Symbol", SYMBOL_PREFIX)
    }

    pub fn footprint_uuid(&self) -> Option<String> {
        self.resource_uuid("footprint", "Footprint", FOOTPRINT_PREFIX)
    }

    pub fn model_seed(&self) -> Option<&str> {
        self.model_uuid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    pub(super) fn fallback_id(&self) -> Option<String> {
        self.lcsc_id()
            .filter(|id| super::api::is_lcsc_id_keyword(id))
            .map(|id| id.trim().to_ascii_uppercase())
    }

    // A partial search hit can still have a usable UUID for the other resource.
    fn resource_uuid(&self, field: &str, attribute: &str, prefix: &str) -> Option<String> {
        [&self.raw[field]["uuid"], &self.raw["attributes"][attribute]]
            .into_iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .find(|id| !id.is_empty())
            .map(str::to_owned)
            .or_else(|| self.fallback_id().map(|id| format!("{prefix}{id}")))
    }
}
#[cfg(test)]
mod tests {
    use super::SearchItem;
    use serde_json::json;

    #[test]
    fn prefers_product_code_for_lcsc_id() {
        let item = SearchItem {
            index: 1,
            display_title: "TYPE-C".to_string(),
            title: String::new(),
            manufacturer: String::new(),
            model_uuid: None,
            raw: json!({
                "product_code": "C2765186",
                "attributes": {
                    "Supplier Part": "C123"
                }
            }),
        };

        assert_eq!(item.lcsc_id().as_deref(), Some("C2765186"));
    }

    #[test]
    fn falls_back_to_supplier_part_for_lcsc_id() {
        let item = SearchItem {
            index: 1,
            display_title: "TYPE-C".to_string(),
            title: String::new(),
            manufacturer: String::new(),
            model_uuid: None,
            raw: json!({
                "attributes": {
                    "Supplier Part": "C2765186"
                }
            }),
        };

        assert_eq!(item.lcsc_id().as_deref(), Some("C2765186"));
    }

    #[test]
    fn falls_back_to_easyeda_symbol_when_lceda_symbol_is_empty() {
        let item = SearchItem {
            index: 1,
            display_title: "3362P-1-103LF_C48997950".to_string(),
            title: "3362P-1-103LF_C48997950".to_string(),
            manufacturer: "JIERR".to_string(),
            model_uuid: None,
            raw: json!({
                "product_code": "C48997950",
                "symbol": null,
                "attributes": {
                    "Symbol": "",
                    "Supplier Part": "C48997950"
                },
                "footprint": {
                    "uuid": "footprint-uuid"
                }
            }),
        };

        assert_eq!(
            item.symbol_uuid().as_deref(),
            Some("easyeda-symbol:C48997950")
        );
        assert_eq!(item.footprint_uuid().as_deref(), Some("footprint-uuid"));
    }

    #[test]
    fn uses_symbol_attribute_when_uuid_field_is_empty() {
        let item = SearchItem {
            index: 1,
            display_title: "component".to_string(),
            title: "component".to_string(),
            manufacturer: String::new(),
            model_uuid: None,
            raw: json!({
                "product_code": "C123",
                "symbol": {"uuid": " "},
                "attributes": {"Symbol": "symbol-uuid"}
            }),
        };

        assert_eq!(item.symbol_uuid().as_deref(), Some("symbol-uuid"));
    }

    #[test]
    fn missing_footprint_uses_supplier_part_and_keeps_native_symbol_and_model() {
        let mut item = SearchItem {
            index: 1,
            display_title: String::new(),
            title: String::new(),
            manufacturer: String::new(),
            model_uuid: Some("native-model".into()),
            raw: json!({
                "symbol": {"uuid": "native-symbol"},
                "attributes": {"Supplier Part": " c2040 ", "Footprint": "  "}
            }),
        };
        assert_eq!(
            item.footprint_uuid().as_deref(),
            Some("easyeda-footprint:C2040")
        );
        assert_eq!(item.symbol_uuid().as_deref(), Some("native-symbol"));
        assert_eq!(item.model_seed(), Some("native-model"));

        item.raw["footprint"] = json!({"uuid": "  "});
        item.raw["attributes"]["Footprint"] = json!("alternate");
        assert_eq!(item.footprint_uuid().as_deref(), Some("alternate"));
        item.raw["footprint"]["uuid"] = json!("primary");
        assert_eq!(item.footprint_uuid().as_deref(), Some("primary"));
    }

    #[test]
    fn unusable_ids_do_not_generate_download_requests() {
        let item = SearchItem {
            index: 1,
            display_title: String::new(),
            title: String::new(),
            manufacturer: String::new(),
            model_uuid: Some("  ".into()),
            raw: json!({"footprint": null, "attributes": {"Supplier Part": "not an LCSC ID"}}),
        };
        assert!(item.footprint_uuid().is_none());
        assert!(item.symbol_uuid().is_none());
        assert!(item.model_seed().is_none());
    }
}
