#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[allow(dead_code)]
mod common;
mod seals;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{commands, forms, storage, user_storage};
    use exports::craft::plugin::dialog_provider;
    use exports::craft::plugin::entry::Guest;
    use serde_json::{Value, json};

    use crate::common::{self, MeasuredBody, PlanError, Step};
    use crate::seals;

    struct Plugin;

    impl Guest for Plugin {
        fn execute(entry: String, params: String) -> Result<String, PluginError> {
            let params: Value =
                serde_json::from_str(&params).map_err(|e| invalid("params", e.to_string()))?;
            common::object(&params).map_err(from_plan)?;
            let result = match entry.as_str() {
                "oring-flange" => run_oring_flange(&params),
                "flat-gasket" => run_flat_gasket(&params),
                "cable-grommet" => run_cable_grommet(&params),
                "pg-gland-cutout" => run_pg_gland(&params),
                "face-oring-groove" => run_face_oring_groove(&params),
                "edit-last" => run_edit_last(),
                other => Err(invalid("entry", format!("unknown entry: {other}"))),
            };
            if result.is_ok() && entry != "edit-last" {
                let _ = commands::run("view.fit", "{}");
                if !is_preview() {
                    let saved = json!({ "entry": entry, "params": params });
                    let _ = storage::put_blob(
                        "last_run.json",
                        saved.to_string().as_bytes(),
                        false,
                        false,
                    );
                    if let Some(sq) = params.get("squeeze_pct").and_then(Value::as_f64) {
                        let _ = user_storage::set("squeeze_pct", &json!(sq).to_string());
                    }
                    if let Some(cl) = params.get("groove_clearance_mm").and_then(Value::as_f64) {
                        let _ = user_storage::set("groove_clearance_mm", &json!(cl).to_string());
                    }
                }
            }
            result
        }
    }

    impl dialog_provider::Guest for Plugin {
        fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
            let parsed: Value =
                serde_json::from_str(&values).map_err(|e| invalid("values", e.to_string()))?;
            let get_f64 = |key: &str| -> Option<f64> {
                user_storage::get(key)
                    .ok()
                    .flatten()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .and_then(|v| v.as_f64())
            };
            Ok(seals::dialog_patches(
                &entry,
                &parsed,
                get_f64("squeeze_pct"),
                get_f64("groove_clearance_mm"),
            )
            .to_string())
        }
    }

    fn is_preview() -> bool {
        commands::run("plugin.preview", "{}")
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("preview")?.as_bool())
            .unwrap_or(false)
    }

    fn run_edit_last() -> Result<String, PluginError> {
        let Ok(bytes) = storage::get_blob(None, "last_run.json", 0, 1_048_576) else {
            return Err(invalid(
                "edit-last",
                "no previous seal or gasket run found in this design yet: create one first",
            ));
        };
        if bytes.is_empty() {
            return Err(invalid(
                "edit-last",
                "no previous seal or gasket run found in this design yet: create one first",
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|e| invalid("edit-last", format!("invalid stored UTF-8: {e}")))?;
        let saved: Value = serde_json::from_str(&text)
            .map_err(|e| invalid("edit-last", format!("invalid stored JSON: {e}")))?;
        let entry = saved
            .get("entry")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("edit-last", "stored run has no entry name"))?;
        let params = saved.get("params").cloned().unwrap_or_else(|| json!({}));
        match forms::open(entry, &params.to_string()) {
            Ok(()) => Ok(json!({"opened": true, "entry": entry, "params": params}).to_string()),
            Err(_) => Ok(json!({
                "opened": false,
                "entry": entry,
                "params": params,
                "note": "Run Edit Last Seal interactively in SolidCraft to reopen the pre-filled dialog."
            })
            .to_string()),
        }
    }

    fn run_steps(steps: &[Step], mut names: Vec<String>) -> Result<Vec<String>, PluginError> {
        let mut sketches: Vec<Value> = Vec::new();
        for step in steps {
            let mut call = step.params.clone();
            common::resolve_sketch_refs(&mut call, &sketches).map_err(from_plan)?;
            if !step.creates
                && let Some(target) = names.get(step.part)
            {
                call["targets"] = json!([target]);
            }
            let reply = commands::run(step.command, &call.to_string())?;
            if step.command == common::SKETCH_CREATE {
                let id = common::sketch_id(&parse(&reply)?)
                    .ok_or_else(|| invalid("reply", "sketch.create gave no sketch id"))?;
                sketches.push(id);
            }
            if step.creates
                && let Some(slot) = names.get_mut(step.part)
            {
                *slot = created(&reply, slot);
            }
        }
        Ok(names)
    }

    fn measure_bodies() -> Result<Vec<MeasuredBody>, PluginError> {
        let measure = parse(&commands::run("inspect.measure", "{}")?)?;
        Ok(common::measured_bodies(&measure))
    }

    fn classify_top_point(body: &str, cx: f64, cy: f64, z_max: f64) -> Option<String> {
        let req = json!({ "body": body, "points": [[cx, cy, z_max]] });
        let reply = commands::run("inspect.classify_points", &req.to_string()).ok()?;
        let val = parse(&reply).ok()?;
        val.get("results")?
            .as_array()?
            .first()?
            .get("face")?
            .as_str()
            .map(String::from)
    }

    fn first(names: &[String]) -> &str {
        names.first().map(String::as_str).unwrap_or_default()
    }

    fn run_oring_flange(params: &Value) -> Result<String, PluginError> {
        let r = seals::oring_flange_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let (steps, metrics) = seals::oring_flange_steps(&r, x);
        let names = run_steps(&steps, vec!["O-Ring Flange".into()])?;
        Ok(seals::oring_reply(&r, &metrics, first(&names)).to_string())
    }

    fn run_flat_gasket(params: &Value) -> Result<String, PluginError> {
        let r = seals::flat_gasket_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let names = run_steps(&seals::flat_gasket_steps(&r, x), vec!["Flat Gasket".into()])?;
        Ok(json!({
            "body": first(&names),
            "inner_bore_mm": r.inner_bore_mm,
            "outer_diameter_mm": r.outer_diameter_mm,
            "thickness_mm": r.thickness_mm,
            "bolt_count": r.bolt_count,
            "print_orientation": "flat_z_up",
            "next_step": "Print flat in TPU/flex filament or export DXF/SVG for laser cutting."
        })
        .to_string())
    }

    fn run_cable_grommet(params: &Value) -> Result<String, PluginError> {
        let r = seals::cable_grommet_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let names = run_steps(
            &seals::cable_grommet_steps(&r, x),
            vec!["Cable Grommet".into()],
        )?;
        Ok(json!({
            "body": first(&names),
            "cable_od_mm": r.cable_od_mm,
            "panel_hole_mm": r.panel_hole_mm,
            "panel_thickness_mm": r.panel_thickness_mm,
            "print_orientation": "flat_z_up",
            "next_step": "Print flat on build plate in TPU (95A recommended) for snap-in panel retention."
        })
        .to_string())
    }

    fn run_pg_gland(params: &Value) -> Result<String, PluginError> {
        let r = seals::pg_gland_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let body = bodies
            .iter()
            .find(|b| b.name == r.target)
            .ok_or_else(|| invalid("targets", format!("panel body '{}' was not found", r.target)))?;
        let cx = (body.min[0] + body.max[0]) * 0.5;
        let cy = (body.min[1] + body.max[1]) * 0.5;
        let top_face = classify_top_point(&r.target, cx, cy, body.max[2]);
        let steps =
            seals::pg_gland_steps(&r, cx, cy, body.min[2], body.max[2]).map_err(from_plan)?;
        let names = run_steps(&steps, vec![r.target.clone()])?;
        Ok(json!({
            "body": first(&names),
            "thread_od_mm": r.thread_od_mm,
            "cutout_diameter_mm": common::round(r.thread_od_mm + r.clearance_mm),
            "anti_rotation_flat": r.anti_rotation_flat,
            "top_face": top_face,
            "print_orientation": "panel_flat",
            "next_step": "Verify locknut clearance against adjacent enclosure walls before manufacturing."
        })
        .to_string())
    }

    fn run_face_oring_groove(params: &Value) -> Result<String, PluginError> {
        let r = seals::face_oring_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let body = bodies
            .iter()
            .find(|b| b.name == r.target)
            .ok_or_else(|| invalid("targets", format!("target body '{}' was not found", r.target)))?;
        let cx = (body.min[0] + body.max[0]) * 0.5;
        let cy = (body.min[1] + body.max[1]) * 0.5;
        let span_xy = (body.max[0] - body.min[0]).min(body.max[1] - body.min[1]);
        let top_face = classify_top_point(&r.target, cx, cy, body.max[2]);
        let (steps, depth, width, fill_pct) =
            seals::face_oring_steps(&r, cx, cy, body.min[2], body.max[2], span_xy)
                .map_err(from_plan)?;
        let names = run_steps(&steps, vec![r.target.clone()])?;
        Ok(json!({
            "body": first(&names),
            "top_face": top_face,
            "oring_cs_mm": common::round(r.oring_cs_mm),
            "groove_depth_mm": common::round(depth),
            "groove_width_mm": common::round(width),
            "gland_fill_pct": common::round(fill_pct),
            "print_orientation": "groove_up_z",
            "next_step": "Keep the grooved face Z-up during printing or CNC machining for smooth seal seating."
        })
        .to_string())
    }

    fn parse(reply: &str) -> Result<Value, PluginError> {
        serde_json::from_str(reply).map_err(|e| invalid("reply", e.to_string()))
    }

    fn created(reply: &str, default: &str) -> String {
        parse(reply)
            .ok()
            .and_then(|v| {
                v.get("created_bodies")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .unwrap_or_else(|| default.to_string())
    }

    fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
        PluginError::InvalidInput(FieldFailure {
            field: field.into(),
            reason: reason.into(),
        })
    }

    fn from_plan(err: PlanError) -> PluginError {
        match err {
            PlanError::Field { field, reason } => PluginError::InvalidInput(FieldFailure {
                field: field.into(),
                reason,
            }),
        }
    }

    export!(Plugin);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::seals;

    #[test]
    fn oring_gland_computes_squeeze_depth_and_fill_ratio() {
        let r = seals::oring_flange_request(&json!({
            "oring_cs_mm": 3.0,
            "squeeze_pct": 20.0,
            "groove_clearance_mm": 1.0,
            "bolt_count": 4
        }))
        .unwrap();
        let m = seals::oring_gland_metrics(&r);
        assert!((m.groove_depth_mm - 2.4).abs() < 1e-6);
        assert!((m.groove_width_mm - 4.0).abs() < 1e-6);
        assert!(m.gland_fill_pct > 65.0 && m.gland_fill_pct < 85.0);
        let (steps, _) = seals::oring_flange_steps(&r, 0.0);
        assert_eq!(steps.len(), 8);
    }

    #[test]
    fn oring_flange_rejects_bolt_circle_groove_collision() {
        let err = seals::oring_flange_request(&json!({
            "bore_mm": 30.0,
            "bolt_circle_mm": 36.0
        }))
        .unwrap_err();
        assert!(matches!(
            err,
            crate::common::PlanError::Field {
                field: "bolt_circle_mm",
                ..
            }
        ));
    }

    #[test]
    fn flat_gasket_builds_ring_and_bolt_holes() {
        let r = seals::flat_gasket_request(&json!({
            "bolt_count": 6
        }))
        .unwrap();
        let steps = seals::flat_gasket_steps(&r, 0.0);
        assert_eq!(steps.len(), 8);
    }

    #[test]
    fn cable_grommet_builds_two_flanges_neck_and_bore() {
        let r = seals::cable_grommet_request(&json!({})).unwrap();
        let steps = seals::cable_grommet_steps(&r, 0.0);
        assert_eq!(steps.len(), 4);
    }

    #[test]
    fn pg_gland_builds_cutout_keyway_and_nut_relief() {
        let r = seals::pg_gland_request(&json!({
            "targets": [{ "type": "body", "name": "Body1" }],
            "thread_od_mm": 20.0,
            "anti_rotation_flat": true,
            "nut_relief_depth_mm": 2.0
        }))
        .unwrap();
        let steps = seals::pg_gland_steps(&r, 50.0, 50.0, 0.0, 10.0).unwrap();
        assert_eq!(steps.len(), 3);
    }

    #[test]
    fn pg_gland_rejects_excessive_nut_relief_depth() {
        let r = seals::pg_gland_request(&json!({
            "targets": [{ "type": "body", "name": "Body1" }],
            "nut_relief_depth_mm": 9.5
        }))
        .unwrap();
        let err = seals::pg_gland_steps(&r, 50.0, 50.0, 0.0, 10.0).unwrap_err();
        assert!(matches!(
            err,
            crate::common::PlanError::Field {
                field: "nut_relief_depth_mm",
                ..
            }
        ));
    }

    #[test]
    fn face_oring_groove_cuts_gland_ring_and_computes_fill() {
        let r = seals::face_oring_request(&json!({
            "targets": [{ "type": "body", "name": "Body1" }],
            "groove_mean_diameter_mm": 50.0
        }))
        .unwrap();
        let (steps, depth, width, fill) =
            seals::face_oring_steps(&r, 50.0, 50.0, 0.0, 6.0, 100.0).unwrap();
        assert_eq!(steps.len(), 2);
        assert!(depth > 1.5 && width > 3.0 && fill > 60.0);
    }

    #[test]
    fn dialog_hook_returns_gland_fill_hint() {
        let patch = seals::dialog_patches("oring-flange", &json!({}), Some(22.0), Some(0.9));
        let hint = patch["squeeze_pct"]["hint"].as_str().unwrap();
        assert!(hint.contains("Fill:"));
        assert!(hint.contains("optimal"));
    }

    #[test]
    fn oring_standard_presets_resolve_as568_and_iso() {
        let r_as568 = seals::oring_flange_request(&json!({
            "oring_standard": "AS568-2xx",
            "oring_cs_mm": 3.0
        }))
        .unwrap();
        assert!((r_as568.oring_cs_mm - 3.53).abs() < 1e-6);

        let r_iso = seals::face_oring_request(&json!({
            "targets": ["Body1"],
            "oring_standard": "ISO-2.0"
        }))
        .unwrap();
        assert!((r_iso.oring_cs_mm - 2.0).abs() < 1e-6);
    }

    #[test]
    fn gland_standard_presets_resolve_m20_and_pg135() {
        let r_m20 = seals::pg_gland_request(&json!({
            "targets": ["Body1"],
            "gland_standard": "M20"
        }))
        .unwrap();
        assert!((r_m20.thread_od_mm - 20.0).abs() < 1e-6);

        let r_pg = seals::pg_gland_request(&json!({
            "targets": ["Body1"],
            "gland_standard": "PG13.5"
        }))
        .unwrap();
        assert!((r_pg.thread_od_mm - 20.4).abs() < 1e-6);
        assert!((r_pg.nut_relief_od_mm - 30.0).abs() < 1e-6);
    }

    #[test]
    fn pg_gland_dialog_hook_returns_cutout_hint() {
        let patch = seals::dialog_patches(
            "pg-gland-cutout",
            &json!({ "gland_standard": "PG13.5", "clearance_mm": 0.4 }),
            None,
            None,
        );
        let hint = patch["gland_standard"]["hint"].as_str().unwrap();
        assert!(hint.contains("20.8"));
        assert_eq!(patch["nut_relief_od_mm"]["default"], 30.0);
    }
}
