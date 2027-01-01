use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::common::{
    OVERRUN, PlanError, Step, block_step, boolean, choice, cylinder_step, field, integer, number,
    round, selection_bodies,
};

#[derive(Debug, Clone, PartialEq)]
pub struct OringFlangeRequest {
    pub bore_mm: f64,
    pub outer_diameter_mm: f64,
    pub thickness_mm: f64,
    pub oring_cs_mm: f64,
    pub squeeze_pct: f64,
    pub groove_clearance_mm: f64,
    pub bolt_count: usize,
    pub bolt_circle_mm: f64,
    pub bolt_hole_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OringGlandMetrics {
    pub groove_depth_mm: f64,
    pub groove_width_mm: f64,
    pub groove_mean_diameter_mm: f64,
    pub gland_fill_pct: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FlatGasketRequest {
    pub inner_bore_mm: f64,
    pub outer_diameter_mm: f64,
    pub thickness_mm: f64,
    pub bolt_count: usize,
    pub bolt_circle_mm: f64,
    pub bolt_hole_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CableGrommetRequest {
    pub cable_od_mm: f64,
    pub panel_hole_mm: f64,
    pub panel_thickness_mm: f64,
    pub flange_od_mm: f64,
    pub flange_thickness_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PgGlandCutoutRequest {
    pub target: String,
    pub thread_od_mm: f64,
    pub clearance_mm: f64,
    pub anti_rotation_flat: bool,
    pub nut_relief_od_mm: f64,
    pub nut_relief_depth_mm: f64,
}

fn resolve_oring_cs(params: &Value) -> Result<(String, f64), PlanError> {
    let std_name = choice(
        params,
        "oring_standard",
        "custom",
        &[
            "custom",
            "AS568-0xx",
            "AS568-1xx",
            "AS568-2xx",
            "AS568-3xx",
            "ISO-2.0",
            "ISO-3.0",
            "ISO-4.0",
        ],
    )?;
    let cs = match std_name.as_str() {
        "AS568-0xx" => 1.78,
        "AS568-1xx" => 2.62,
        "AS568-2xx" => 3.53,
        "AS568-3xx" => 5.33,
        "ISO-2.0" => 2.0,
        "ISO-3.0" => 3.0,
        "ISO-4.0" => 4.0,
        _ => number(params, "oring_cs_mm", 3.0, (1.5, 7.0))?,
    };
    Ok((std_name, cs))
}

fn gland_standard_dims(std_name: &str) -> Option<(f64, f64)> {
    match std_name {
        "M12" => Some((12.0, 20.0)),
        "M16" => Some((16.0, 24.0)),
        "M20" => Some((20.0, 28.0)),
        "M25" => Some((25.0, 34.0)),
        "M32" => Some((32.0, 42.0)),
        "PG7" => Some((12.5, 20.0)),
        "PG9" => Some((15.2, 24.0)),
        "PG11" => Some((18.6, 28.0)),
        "PG13.5" => Some((20.4, 30.0)),
        "PG16" => Some((22.5, 32.0)),
        "PG21" => Some((28.3, 40.0)),
        _ => None,
    }
}

pub fn oring_flange_request(params: &Value) -> Result<OringFlangeRequest, PlanError> {
    let bore_mm = number(params, "bore_mm", 25.0, (8.0, 200.0))?;
    let outer_diameter_mm = number(params, "outer_diameter_mm", 80.0, (30.0, 350.0))?;
    let thickness_mm = number(params, "thickness_mm", 10.0, (4.0, 35.0))?;
    let (_oring_std, oring_cs_mm) = resolve_oring_cs(params)?;
    let squeeze_pct = number(params, "squeeze_pct", 22.0, (12.0, 35.0))?;
    let groove_clearance_mm = number(params, "groove_clearance_mm", 0.9, (0.3, 2.5))?;
    let bolt_count = integer(params, "bolt_count", 4, (3, 12))? as usize;
    let bolt_circle_mm = number(params, "bolt_circle_mm", 62.0, (20.0, 320.0))?;
    let bolt_hole_mm = number(params, "bolt_hole_mm", 5.5, (2.5, 18.0))?;

    let groove_w = oring_cs_mm + groove_clearance_mm;
    let groove_d = oring_cs_mm * (1.0 - squeeze_pct / 100.0);
    if groove_d >= thickness_mm - 2.0 {
        return Err(field(
            "thickness_mm",
            "flange thickness must leave at least 2 mm beneath the O-ring groove",
        ));
    }
    let groove_mean_d = bore_mm + 2.0 * (groove_w * 0.5 + 3.0);
    if bolt_circle_mm - bolt_hole_mm <= groove_mean_d + groove_w + 3.0 {
        return Err(field(
            "bolt_circle_mm",
            "bolt circle interferes with the O-ring gland groove",
        ));
    }
    if bolt_circle_mm + bolt_hole_mm >= outer_diameter_mm - 2.0 {
        return Err(field(
            "outer_diameter_mm",
            "outer diameter is too small for the bolt circle and bolt holes",
        ));
    }

    Ok(OringFlangeRequest {
        bore_mm,
        outer_diameter_mm,
        thickness_mm,
        oring_cs_mm,
        squeeze_pct,
        groove_clearance_mm,
        bolt_count,
        bolt_circle_mm,
        bolt_hole_mm,
    })
}

pub fn oring_gland_metrics(r: &OringFlangeRequest) -> OringGlandMetrics {
    let groove_depth_mm = r.oring_cs_mm * (1.0 - r.squeeze_pct / 100.0);
    let groove_width_mm = r.oring_cs_mm + r.groove_clearance_mm;
    let groove_mean_diameter_mm = r.bore_mm + 2.0 * (groove_width_mm * 0.5 + 3.0);
    let oring_area = PI * (r.oring_cs_mm * 0.5).powi(2);
    let gland_area = groove_depth_mm * groove_width_mm;
    let gland_fill_pct = (oring_area / gland_area.max(1e-6)) * 100.0;
    OringGlandMetrics {
        groove_depth_mm,
        groove_width_mm,
        groove_mean_diameter_mm,
        gland_fill_pct,
    }
}

pub fn oring_flange_steps(r: &OringFlangeRequest, x0: f64) -> (Vec<Step>, OringGlandMetrics) {
    let m = oring_gland_metrics(r);
    let cx = x0 + r.outer_diameter_mm * 0.5;
    let cy = r.outer_diameter_mm * 0.5;
    let groove_od = m.groove_mean_diameter_mm + m.groove_width_mm;
    let groove_id = m.groove_mean_diameter_mm - m.groove_width_mm;
    let z_groove = r.thickness_mm - m.groove_depth_mm;

    let mut steps = vec![
        // Flange disc
        cylinder_step(
            0,
            true,
            "O-Ring Flange",
            [cx, cy, 0.0],
            r.outer_diameter_mm,
            r.thickness_mm,
            "new",
        ),
        // Cut O-ring outer groove cylinder
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, z_groove],
            groove_od,
            m.groove_depth_mm + OVERRUN,
            "cut",
        ),
        // Restore inner gland land (ring)
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, z_groove - 0.1],
            groove_id,
            m.groove_depth_mm + 0.1,
            "join",
        ),
        // Cut central bore
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, -OVERRUN],
            r.bore_mm,
            r.thickness_mm + 2.0 * OVERRUN,
            "cut",
        ),
    ];

    for i in 0..r.bolt_count {
        let angle = 2.0 * PI * (i as f64) / (r.bolt_count as f64);
        let bx = cx + (r.bolt_circle_mm * 0.5) * angle.cos();
        let by = cy + (r.bolt_circle_mm * 0.5) * angle.sin();
        steps.push(cylinder_step(
            0,
            false,
            "",
            [bx, by, -OVERRUN],
            r.bolt_hole_mm,
            r.thickness_mm + 2.0 * OVERRUN,
            "cut",
        ));
    }

    (steps, m)
}

pub fn flat_gasket_request(params: &Value) -> Result<FlatGasketRequest, PlanError> {
    let inner_bore_mm = number(params, "inner_bore_mm", 28.0, (6.0, 220.0))?;
    let outer_diameter_mm = number(params, "outer_diameter_mm", 82.0, (24.0, 350.0))?;
    let thickness_mm = number(params, "thickness_mm", 2.0, (0.5, 10.0))?;
    let bolt_count = integer(params, "bolt_count", 4, (0, 12))? as usize;
    let bolt_circle_mm = number(params, "bolt_circle_mm", 62.0, (16.0, 320.0))?;
    let bolt_hole_mm = number(params, "bolt_hole_mm", 5.5, (2.5, 18.0))?;

    if outer_diameter_mm <= inner_bore_mm + 8.0 {
        return Err(field(
            "outer_diameter_mm",
            "outer diameter must exceed inner bore by more than 8 mm",
        ));
    }
    if bolt_count > 0 {
        if bolt_circle_mm - bolt_hole_mm <= inner_bore_mm + 2.0 {
            return Err(field(
                "bolt_circle_mm",
                "bolt holes break into the inner gasket bore",
            ));
        }
        if bolt_circle_mm + bolt_hole_mm >= outer_diameter_mm - 2.0 {
            return Err(field(
                "outer_diameter_mm",
                "bolt holes break out of the outer gasket perimeter",
            ));
        }
    }

    Ok(FlatGasketRequest {
        inner_bore_mm,
        outer_diameter_mm,
        thickness_mm,
        bolt_count,
        bolt_circle_mm,
        bolt_hole_mm,
    })
}

pub fn flat_gasket_steps(r: &FlatGasketRequest, x0: f64) -> Vec<Step> {
    let cx = x0 + r.outer_diameter_mm * 0.5;
    let cy = r.outer_diameter_mm * 0.5;
    let mut steps = vec![
        cylinder_step(
            0,
            true,
            "Flat Gasket",
            [cx, cy, 0.0],
            r.outer_diameter_mm,
            r.thickness_mm,
            "new",
        ),
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, -OVERRUN],
            r.inner_bore_mm,
            r.thickness_mm + 2.0 * OVERRUN,
            "cut",
        ),
    ];
    for i in 0..r.bolt_count {
        let angle = 2.0 * PI * (i as f64) / (r.bolt_count as f64);
        let bx = cx + (r.bolt_circle_mm * 0.5) * angle.cos();
        let by = cy + (r.bolt_circle_mm * 0.5) * angle.sin();
        steps.push(cylinder_step(
            0,
            false,
            "",
            [bx, by, -OVERRUN],
            r.bolt_hole_mm,
            r.thickness_mm + 2.0 * OVERRUN,
            "cut",
        ));
    }
    steps
}

pub fn cable_grommet_request(params: &Value) -> Result<CableGrommetRequest, PlanError> {
    let cable_od_mm = number(params, "cable_od_mm", 8.0, (2.0, 40.0))?;
    let panel_hole_mm = number(params, "panel_hole_mm", 16.0, (6.0, 80.0))?;
    let panel_thickness_mm = number(params, "panel_thickness_mm", 2.5, (0.8, 12.0))?;
    let flange_od_mm = number(params, "flange_od_mm", 22.0, (10.0, 100.0))?;
    let flange_thickness_mm = number(params, "flange_thickness_mm", 2.0, (1.0, 6.0))?;

    if panel_hole_mm <= cable_od_mm + 3.0 {
        return Err(field(
            "panel_hole_mm",
            "panel hole must exceed cable OD by more than 3 mm",
        ));
    }
    if flange_od_mm <= panel_hole_mm + 2.0 {
        return Err(field(
            "flange_od_mm",
            "grommet flange OD must exceed panel hole diameter by more than 2 mm",
        ));
    }

    Ok(CableGrommetRequest {
        cable_od_mm,
        panel_hole_mm,
        panel_thickness_mm,
        flange_od_mm,
        flange_thickness_mm,
    })
}

pub fn cable_grommet_steps(r: &CableGrommetRequest, x0: f64) -> Vec<Step> {
    let cx = x0 + r.flange_od_mm * 0.5;
    let cy = r.flange_od_mm * 0.5;
    let total_h = 2.0 * r.flange_thickness_mm + r.panel_thickness_mm;
    vec![
        // Bottom flange
        cylinder_step(
            0,
            true,
            "Cable Grommet",
            [cx, cy, 0.0],
            r.flange_od_mm,
            r.flange_thickness_mm,
            "new",
        ),
        // Waist neck through panel
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, r.flange_thickness_mm - 0.1],
            r.panel_hole_mm,
            r.panel_thickness_mm + 0.2,
            "join",
        ),
        // Top retention flange
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, r.flange_thickness_mm + r.panel_thickness_mm],
            r.flange_od_mm,
            r.flange_thickness_mm,
            "join",
        ),
        // Central cable bore
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, -OVERRUN],
            r.cable_od_mm,
            total_h + 2.0 * OVERRUN,
            "cut",
        ),
    ]
}

pub fn pg_gland_request(params: &Value) -> Result<PgGlandCutoutRequest, PlanError> {
    let targets = selection_bodies(params, "targets")?;
    let target = targets
        .into_iter()
        .next()
        .ok_or_else(|| field("targets", "select a panel body for the cable gland cutout"))?;
    let gland_std = choice(
        params,
        "gland_standard",
        "custom",
        &[
            "custom", "M12", "M16", "M20", "M25", "M32", "PG7", "PG9", "PG11", "PG13.5", "PG16",
            "PG21",
        ],
    )?;
    let (thread_od_mm, default_nut_od) = match gland_standard_dims(&gland_std) {
        Some((od, nut_od)) => (od, nut_od),
        None => (number(params, "thread_od_mm", 20.0, (10.0, 64.0))?, 28.0),
    };
    let clearance_mm = number(params, "clearance_mm", 0.4, (0.1, 1.5))?;
    let anti_rotation_flat = boolean(params, "anti_rotation_flat", true)?;
    let nut_relief_od_mm = number(params, "nut_relief_od_mm", default_nut_od, (14.0, 90.0))?;
    let nut_relief_depth_mm = number(params, "nut_relief_depth_mm", 0.0, (0.0, 12.0))?;

    if nut_relief_depth_mm > 0.0 && nut_relief_od_mm <= thread_od_mm + clearance_mm + 2.0 {
        return Err(field(
            "nut_relief_od_mm",
            "nut relief diameter must exceed cutout hole diameter by more than 2 mm",
        ));
    }

    Ok(PgGlandCutoutRequest {
        target,
        thread_od_mm,
        clearance_mm,
        anti_rotation_flat,
        nut_relief_od_mm,
        nut_relief_depth_mm,
    })
}

pub fn pg_gland_steps(
    r: &PgGlandCutoutRequest,
    cx: f64,
    cy: f64,
    z_min: f64,
    z_max: f64,
) -> Result<Vec<Step>, PlanError> {
    let hole_d = r.thread_od_mm + r.clearance_mm;
    let panel_t = z_max - z_min;
    if r.nut_relief_depth_mm >= panel_t - 1.0 {
        return Err(field(
            "nut_relief_depth_mm",
            "nut relief depth leaves less than 1 mm of panel wall",
        ));
    }
    let mut steps = vec![cylinder_step(
        0,
        false,
        "",
        [cx, cy, z_min - OVERRUN],
        hole_d,
        panel_t + 2.0 * OVERRUN,
        "cut",
    )];

    if r.anti_rotation_flat {
        // Keyway notch at +Y edge of the gland hole
        let key_w = (hole_d * 0.16).clamp(2.2, 5.0);
        let key_d = (hole_d * 0.08).clamp(1.2, 2.8);
        steps.push(block_step(
            0,
            false,
            "",
            [cx - key_w * 0.5, cy + hole_d * 0.5 - 0.5, z_min - OVERRUN],
            [cx + key_w * 0.5, cy + hole_d * 0.5 + key_d, z_max + OVERRUN],
            "cut",
        ));
    }

    if r.nut_relief_depth_mm > 0.0 {
        steps.push(cylinder_step(
            0,
            false,
            "",
            [cx, cy, z_max - r.nut_relief_depth_mm],
            r.nut_relief_od_mm,
            r.nut_relief_depth_mm + OVERRUN,
            "cut",
        ));
    }

    Ok(steps)
}

pub fn oring_reply(r: &OringFlangeRequest, m: &OringGlandMetrics, body: &str) -> Value {
    json!({
        "body": body,
        "bore_mm": r.bore_mm,
        "outer_diameter_mm": r.outer_diameter_mm,
        "oring_cs_mm": round(r.oring_cs_mm),
        "groove_depth_mm": round(m.groove_depth_mm),
        "groove_width_mm": round(m.groove_width_mm),
        "groove_mean_diameter_mm": round(m.groove_mean_diameter_mm),
        "gland_fill_pct": round(m.gland_fill_pct),
        "bolt_count": r.bolt_count,
        "print_orientation": "groove_up_z",
        "next_step": "Print with the O-ring groove facing up (Z+) for clean gland walls, or export STEP for CNC turning."
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct FaceOringGrooveRequest {
    pub target: String,
    pub groove_mean_diameter_mm: f64,
    pub oring_cs_mm: f64,
    pub squeeze_pct: f64,
    pub groove_clearance_mm: f64,
}

pub fn face_oring_request(params: &Value) -> Result<FaceOringGrooveRequest, PlanError> {
    let targets = selection_bodies(params, "targets")?;
    let target = targets
        .into_iter()
        .next()
        .ok_or_else(|| field("targets", "select a body for the face O-ring groove"))?;
    let groove_mean_diameter_mm = number(params, "groove_mean_diameter_mm", 50.0, (12.0, 300.0))?;
    let (_oring_std, oring_cs_mm) = resolve_oring_cs(params)?;
    let squeeze_pct = number(params, "squeeze_pct", 22.0, (12.0, 35.0))?;
    let groove_clearance_mm = number(params, "groove_clearance_mm", 0.9, (0.3, 2.5))?;
    let groove_w = oring_cs_mm + groove_clearance_mm;
    if groove_mean_diameter_mm <= groove_w + 4.0 {
        return Err(field(
            "groove_mean_diameter_mm",
            "groove diameter is too small for the O-ring cross-section",
        ));
    }
    Ok(FaceOringGrooveRequest {
        target,
        groove_mean_diameter_mm,
        oring_cs_mm,
        squeeze_pct,
        groove_clearance_mm,
    })
}

pub fn face_oring_steps(
    r: &FaceOringGrooveRequest,
    cx: f64,
    cy: f64,
    z_min: f64,
    z_max: f64,
    span_xy: f64,
) -> Result<(Vec<Step>, f64, f64, f64), PlanError> {
    let groove_depth = r.oring_cs_mm * (1.0 - r.squeeze_pct / 100.0);
    let groove_width = r.oring_cs_mm + r.groove_clearance_mm;
    let groove_od = r.groove_mean_diameter_mm + groove_width;
    let groove_id = r.groove_mean_diameter_mm - groove_width;
    if groove_od >= span_xy - 2.0 {
        return Err(field(
            "groove_mean_diameter_mm",
            "groove outer diameter exceeds the target face footprint",
        ));
    }
    if groove_depth >= (z_max - z_min) - 1.5 {
        return Err(field(
            "oring_cs_mm",
            "groove depth leaves less than 1.5 mm of wall beneath the face",
        ));
    }
    let z_groove = z_max - groove_depth;
    let steps = vec![
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, z_groove],
            groove_od,
            groove_depth + OVERRUN,
            "cut",
        ),
        cylinder_step(
            0,
            false,
            "",
            [cx, cy, z_groove - 0.1],
            groove_id,
            groove_depth + 0.1,
            "join",
        ),
    ];
    let oring_area = PI * (r.oring_cs_mm * 0.5).powi(2);
    let fill_pct = (oring_area / (groove_depth * groove_width).max(1e-6)) * 100.0;
    Ok((steps, groove_depth, groove_width, fill_pct))
}

pub fn dialog_patches(
    entry: &str,
    values: &Value,
    saved_squeeze: Option<f64>,
    saved_clearance: Option<f64>,
) -> Value {
    let mut patched = values.clone();
    if let Some(obj) = patched.as_object_mut() {
        if obj.get("squeeze_pct").is_none()
            && let Some(s) = saved_squeeze
        {
            obj.insert("squeeze_pct".into(), json!(s));
        }
        if obj.get("groove_clearance_mm").is_none()
            && let Some(c) = saved_clearance
        {
            obj.insert("groove_clearance_mm".into(), json!(c));
        }
    }

    match entry {
        "oring-flange" => {
            let Ok(r) = oring_flange_request(&patched) else {
                return json!({});
            };
            let m = oring_gland_metrics(&r);
            let status = if (65.0..=85.0).contains(&m.gland_fill_pct) {
                "optimal 65-85%"
            } else {
                "check squeeze/clearance"
            };
            let mut out = json!({
                "squeeze_pct": {
                    "hint": format!(
                        "Groove: {:.2} mm deep × {:.2} mm wide | Fill: {:.1}% ({})",
                        m.groove_depth_mm, m.groove_width_mm, m.gland_fill_pct, status
                    )
                }
            });
            if let Some(s) = saved_squeeze
                && (12.0..=35.0).contains(&s)
            {
                out["squeeze_pct"]["default"] = json!(s);
            }
            if let Some(c) = saved_clearance
                && (0.3..=2.5).contains(&c)
            {
                out["groove_clearance_mm"] = json!({ "default": c });
            }
            out
        }
        "flat-gasket" => {
            let Ok(r) = flat_gasket_request(&patched) else {
                return json!({});
            };
            let ring_area =
                PI * ((r.outer_diameter_mm * 0.5).powi(2) - (r.inner_bore_mm * 0.5).powi(2));
            let hole_area = (r.bolt_count as f64) * PI * (r.bolt_hole_mm * 0.5).powi(2);
            json!({
                "outer_diameter_mm": {
                    "hint": format!(
                        "Net seal area: {:.0} mm² | Bolt pitch R: {:.1} mm",
                        (ring_area - hole_area).max(0.0),
                        r.bolt_circle_mm * 0.5
                    )
                }
            })
        }
        "pg-gland-cutout" => {
            let std_name = patched
                .get("gland_standard")
                .and_then(Value::as_str)
                .unwrap_or("custom");
            let (od, nut_od) = gland_standard_dims(std_name).unwrap_or_else(|| {
                (
                    patched
                        .get("thread_od_mm")
                        .and_then(Value::as_f64)
                        .unwrap_or(20.0),
                    28.0,
                )
            });
            let cl = patched
                .get("clearance_mm")
                .and_then(Value::as_f64)
                .unwrap_or(0.4);
            json!({
                "gland_standard": {
                    "hint": format!(
                        "Cutout Ø{:.1} mm (thread {:.1} + {:.2} mm) | Suggested locknut relief Ø{:.0} mm",
                        od + cl, od, cl, nut_od
                    )
                },
                "nut_relief_od_mm": {
                    "default": nut_od
                }
            })
        }
        "face-oring-groove" => {
            let cs = resolve_oring_cs(&patched).map(|(_, v)| v).unwrap_or(3.0);
            let sq = patched
                .get("squeeze_pct")
                .and_then(Value::as_f64)
                .unwrap_or(22.0);
            let cl = patched
                .get("groove_clearance_mm")
                .and_then(Value::as_f64)
                .unwrap_or(0.9);
            let depth = cs * (1.0 - sq / 100.0);
            let width = cs + cl;
            let fill = (PI * (cs * 0.5).powi(2) / (depth * width).max(1e-6)) * 100.0;
            json!({
                "squeeze_pct": {
                    "hint": format!("CS {:.2} mm | Groove: {:.2} × {:.2} mm | Gland fill: {:.1}%", cs, depth, width, fill)
                }
            })
        }
        _ => json!({}),
    }
}
