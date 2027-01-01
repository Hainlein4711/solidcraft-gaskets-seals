#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[allow(dead_code)]
mod common;
mod seals;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{commands, forms, storage};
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
                }
            }
            result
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
        let steps = seals::pg_gland_steps(&r, cx, cy, body.min[2], body.max[2]).map_err(from_plan)?;
        let names = run_steps(&steps, vec![r.target.clone()])?;
        Ok(json!({
            "body": first(&names),
            "cutout_diameter_mm": common::round(r.thread_od_mm + r.clearance_mm),
            "anti_rotation_flat": r.anti_rotation_flat,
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
            PlanError::Field { field, reason } => {
                PluginError::InvalidInput(FieldFailure {
                    field: field.into(),
                    reason,
                })
            }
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
        // 1 flange + groove cut + land join + bore cut + 4 bolt holes = 8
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
        // 1 disc + 1 bore + 6 bolt holes = 8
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
}
