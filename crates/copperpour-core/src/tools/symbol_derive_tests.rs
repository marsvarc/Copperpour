//! `derive_symbol` (#834) against `tests/fixtures/derive_symbol_kicad10.kicad_sym`
//! (KiCad 10.0.8's stock `Device:D_Schottky` with a footprint, datasheet and two
//! custom fields, and stock `power:GND`); see its README.

use super::*;
use crate::router::ToolRouter;
use crate::tools::ServerConfig;
use std::sync::Arc;

const LIBRARY: &str = include_str!("../../tests/fixtures/derive_symbol_kicad10.kicad_sym");
/// KiCad's `sym upgrade --force` of the library after the four derives of
/// `four_derives_are_written_as_kicad_saves_them`.
const DERIVED: &str = include_str!("../../tests/fixtures/derive_symbol_kicad10.derived.kicad_sym");

fn ctx() -> ToolContext {
    ToolContext::new(
        ServerConfig {
            kicad_cli: String::new(),
            kicad_binary: String::new(),
            ipc_address: String::new(),
            project_dir: None,
            jlcpcb_db_path: None,
            auto_load_toolsets: false,
            eager_toolsets: false,
        },
        Arc::new(ToolRouter::new()),
    )
}

fn library() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Parts.kicad_sym");
    std::fs::write(&path, LIBRARY).unwrap();
    (dir, path)
}

async fn derive(path: &std::path::Path, mut args: serde_json::Value) -> (bool, serde_json::Value) {
    args["library_path"] = json!(path);
    let result = handle_derive_symbol(&args, &ctx()).await.unwrap();
    let text = match result.content.first() {
        Some(crate::mcp::protocol::ToolContent::Text { text }) => text.clone(),
        other => panic!("expected text, got {other:?}"),
    };
    (
        result.is_error,
        serde_json::from_str(&text).unwrap_or(json!({ "text": text })),
    )
}

/// A plain derive, one keeping the footprint and the user fields with new
/// values, one from a power symbol and one from a derived symbol: the file
/// is what KiCad 10.0.8 saves after loading it, byte for byte, so each symbol
/// sits where KiCad's order puts it and carries what KiCad writes for it
/// (including the parent's keywords and footprint filters).
#[tokio::test]
async fn four_derives_are_written_as_kicad_saves_them() {
    let (_dir, path) = library();
    for args in [
        json!({"parent": "D_Schottky", "name": "BAT54J"}),
        json!({"parent": "D_Schottky", "name": "BAT54C", "keep_footprint": true,
               "transfer_user_fields": true, "keep_user_field_content": true,
               "value": "BAT54C", "fields": {"MPN": "BAT54C"}}),
        json!({"parent": "GND", "name": "GND_ISO"}),
        json!({"parent": "BAT54J", "name": "AAA"}),
    ] {
        let (refused, body) = derive(&path, args.clone()).await;
        assert!(!refused, "{args}: {body}");
    }
    assert_eq!(
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n"),
        DERIVED
    );
}

/// The dialog's rules for the copied fields, and the answer's fields.
#[tokio::test]
async fn the_copied_fields_follow_kicads_dialog() {
    let (_dir, path) = library();
    let (refused, plain) = derive(&path, json!({"parent": "D_Schottky", "name": "P1"})).await;
    assert!(!refused, "{plain}");
    assert_eq!(plain["fields"]["Value"], "D_Schottky", "{plain}");
    assert_eq!(plain["fields"]["Footprint"], "", "{plain}");
    assert_eq!(plain["fields"]["Datasheet"], "", "{plain}");
    assert!(plain["fields"].get("MPN").is_none(), "{plain}");

    let (refused, kept) = derive(
        &path,
        json!({"parent": "D_Schottky", "name": "P2", "keep_footprint": true,
               "keep_datasheet": true, "transfer_user_fields": true}),
    )
    .await;
    assert!(!refused, "{kept}");
    assert_eq!(kept["fields"]["Footprint"], "Diode_SMD:D_SOD-323", "{kept}");
    assert_eq!(
        kept["fields"]["Datasheet"], "https://example.com/bat54.pdf",
        "{kept}"
    );
    assert_eq!(kept["fields"]["MPN"], "", "{kept}");
    assert_eq!(kept["fields"]["Manufacturer"], "", "{kept}");

    let (refused, power) = derive(&path, json!({"parent": "GND", "name": "GND_ISO"})).await;
    assert!(!refused, "{power}");
    assert_eq!(power["fields"]["Value"], "GND_ISO", "{power}");
}

/// `reference_prefix`, `value` and `datasheet` are set after the dialog's
/// rules, as an edit in the Symbol Properties dialog after creating it would
/// set them: they win over the copied Value and over `keep_datasheet`, and
/// `changes` lists them.
#[tokio::test]
async fn reference_value_and_datasheet_are_set_on_the_new_symbol() {
    let (_dir, path) = library();
    let (refused, body) = derive(
        &path,
        json!({"parent": "D_Schottky", "name": "BAT54W", "keep_datasheet": true,
               "reference_prefix": "DS", "value": "BAT54W",
               "datasheet": "https://example.com/bat54w.pdf"}),
    )
    .await;
    assert!(!refused, "{body}");
    assert_eq!(body["fields"]["Reference"], "DS", "{body}");
    assert_eq!(body["fields"]["Value"], "BAT54W", "{body}");
    assert_eq!(
        body["fields"]["Datasheet"], "https://example.com/bat54w.pdf",
        "{body}"
    );
    for (field, previous) in [
        ("Reference", "D"),
        ("Value", "D_Schottky"),
        ("Datasheet", "https://example.com/bat54.pdf"),
    ] {
        assert_eq!(
            body["changes"][field]["previous"], previous,
            "{field}: {body}"
        );
    }

    // '~' is KiCad's "no datasheet", written empty, as set_symbol_properties writes it.
    let (refused, body) = derive(
        &path,
        json!({"parent": "D_Schottky", "name": "BAT54X", "keep_datasheet": true,
               "datasheet": "~"}),
    )
    .await;
    assert!(!refused, "{body}");
    assert_eq!(body["fields"]["Datasheet"], "", "{body}");
}

/// A parent whose chain of `(extends …)` loops, through another symbol or to
/// itself, is refused by name before writing (#834): KiCad's
/// `LIB_SYMBOL::GetRootSymbol` stops at the cycle, so there is no root to
/// draw from.
#[tokio::test]
async fn a_parent_whose_chain_loops_is_refused() {
    let header = |name: &str| format!("\t(symbol \"{name}\"\n");
    let extends =
        |name: &str, parent: &str| format!("{}\t\t(extends \"{parent}\")\n", header(name));
    assert_eq!(LIBRARY.matches(&header("D_Schottky")).count(), 1);
    assert_eq!(LIBRARY.matches(&header("GND")).count(), 1);
    let through_gnd = LIBRARY
        .replace(&header("D_Schottky"), &extends("D_Schottky", "GND"))
        .replace(&header("GND"), &extends("GND", "D_Schottky"));
    let to_itself = LIBRARY.replace(&header("D_Schottky"), &extends("D_Schottky", "D_Schottky"));
    for (source, cycle) in [
        (through_gnd, "D_Schottky -> GND -> D_Schottky"),
        (to_itself, "D_Schottky -> D_Schottky"),
    ] {
        let (_dir, path) = library();
        std::fs::write(&path, &source).unwrap();
        let (refused, body) = derive(&path, json!({"parent": "D_Schottky", "name": "X1"})).await;
        assert!(refused, "{body}");
        assert_eq!(body["error"]["field"], "parent", "{body}");
        assert!(body.to_string().contains(cycle), "{body}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), source);
    }
}

/// A taken name, a missing parent and a non-boolean option are refused, and
/// the library is left as it was.
#[tokio::test]
async fn bad_requests_are_refused_before_writing() {
    let (_dir, path) = library();
    for (args, field) in [
        (json!({"parent": "D_Schottky", "name": "GND"}), "name"),
        (json!({"parent": "Missing", "name": "X1"}), "symbol_name"),
        (
            json!({"parent": "D_Schottky", "name": "X1", "keep_footprint": "yes"}),
            "keep_footprint",
        ),
        (json!({"parent": "D_Schottky", "name": " X1"}), "name"),
        (
            json!({"parent": "D_Schottky", "name": "X1", "reference_prefix": "1?"}),
            "reference_prefix",
        ),
        (
            json!({"parent": "D_Schottky", "name": "X1", "value": 5}),
            "value",
        ),
    ] {
        let (refused, body) = derive(&path, args.clone()).await;
        assert!(refused, "{args}: {body}");
        assert_eq!(body["error"]["field"], field, "{args}: {body}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), LIBRARY, "{args}");
    }
}
