use std::f64::consts::PI;

use serde_json::{Value, json};

use crate::common::{
    OVERRUN, PlanError, Step, block_step, boolean, cylinder_step, field, integer, number, round,
    selection_bodies,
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

pub fn oring_flange_request(params: &Value) -> Result<OringFlangeRequest, PlanError> {
    let bore_mm = number(params, "bore_mm", 25.0, (8.0, 200.0))?;
    let outer_diameter_mm = number(params, "outer_diameter_mm", 80.0, (30.0, 350.0))?;
    let thickness_mm = number(params, "thickness_mm", 10.0, (4.0, 35.0))?;
    let oring_cs_mm = number(params, "oring_cs_mm", 3.0, (1.5, 7.0))?;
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
    let thread_od_mm = number(params, "thread_od_mm", 20.0, (10.0, 64.0))?;
    let clearance_mm = number(params, "clearance_mm", 0.4, (0.1, 1.5))?;
    let anti_rotation_flat = boolean(params, "anti_rotation_flat", true)?;
    let nut_relief_od_mm = number(params, "nut_relief_od_mm", 28.0, (14.0, 90.0))?;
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
        "groove_depth_mm": round(m.groove_depth_mm),
        "groove_width_mm": round(m.groove_width_mm),
        "groove_mean_diameter_mm": round(m.groove_mean_diameter_mm),
        "gland_fill_pct": round(m.gland_fill_pct),
        "bolt_count": r.bolt_count,
    })
}
