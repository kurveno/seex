use super::converter::sanitize_name;
use crate::easyeda::{ComponentData, EasyedaApi};
use crate::error::Result;
use crate::kicad::{KicadExportOptions, LibraryManager};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Default)]
pub struct ModelStageStatus {
    step_downloads: AtomicUsize,
    active_steps: Mutex<HashMap<String, Instant>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelExportStatus {
    Missing,
    Skipped,
    Written,
}

impl ModelStageStatus {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn summary(&self) -> String {
        let active_count = self.step_downloads.load(Ordering::Relaxed);
        if active_count == 0 {
            return "step:0".to_string();
        }

        let slowest = self.active_steps.lock().ok().and_then(|active_steps| {
            active_steps
                .iter()
                .max_by_key(|(_, started)| started.elapsed())
                .map(|(id, started)| (id.clone(), started.elapsed().as_secs()))
        });

        match slowest {
            Some((id, elapsed)) => format!("step:{} slow:{} {}s", active_count, id, elapsed),
            None => format!("step:{}", active_count),
        }
    }

    fn start_step(&self, lcsc_id: &str) {
        self.step_downloads.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut active_steps) = self.active_steps.lock() {
            active_steps.insert(lcsc_id.to_string(), Instant::now());
        }
    }

    fn finish_step(&self, lcsc_id: &str) {
        decrement(&self.step_downloads);
        if let Ok(mut active_steps) = self.active_steps.lock() {
            active_steps.remove(lcsc_id);
        }
    }
}

pub async fn convert_3d_model(
    args: &KicadExportOptions,
    api: &EasyedaApi,
    component_data: &ComponentData,
    lib_manager: &LibraryManager,
    lcsc_id: &str,
    model_status: &ModelStageStatus,
    placement: &mut Option<crate::model_placement::Placement>,
    pads: &[crate::model_placement::PadRef],
    record: Option<crate::model_placement::Record>,
) -> Result<ModelExportStatus> {
    let Some(model_info) = &component_data.model_3d else {
        log::warn!("No 3D model metadata available for this component");
        return Ok(ModelExportStatus::Missing);
    };

    let model_name = format!("{}_{}", sanitize_name(&model_info.title), lcsc_id);
    let step_path = lib_manager.get_step_path(&model_name);
    let need_step = args.force || !step_path.exists();

    if !need_step {
        log::debug!("Skipped existing STEP model: {}", model_name);
        // The footprint still needs the placement, so read the model already on disk.
        if let Ok(bytes) = std::fs::read(&step_path) {
            let choice = crate::model_placement::choose_for_component(
                component_data,
                &bytes,
                pads,
                crate::model_placement::Frame::Kicad,
                record,
            );
            report(lcsc_id, &choice);
            *placement = Some(choice.placement);
        }
        return Ok(ModelExportStatus::Skipped);
    }

    model_status.start_step(lcsc_id);
    let result = api.download_3d_step(&model_info.uuid).await;
    model_status.finish_step(lcsc_id);

    match result {
        Ok(step_data) => {
            let step_data = args.models.clean(lcsc_id, &step_data);
            // The outline decides where the model's own origin sits inside the model, so the
            // placement has to be measured from the same bytes that are written.
            let choice = crate::model_placement::choose_for_component(
                component_data,
                &step_data,
                pads,
                crate::model_placement::Frame::Kicad,
                record,
            );
            report(lcsc_id, &choice);
            *placement = Some(choice.placement);
            lib_manager.write_step_model(&model_name, &step_data)?;
            log::debug!("Wrote STEP model: {}", model_name);
            Ok(ModelExportStatus::Written)
        }
        Err(error) if args.has_non_3d_target() => {
            log::warn!(
                "{lcsc_id}: 3D model unavailable, continuing with the requested library data: {error}"
            );
            Ok(ModelExportStatus::Missing)
        }
        Err(e) => Err(e),
    }
}

/// Says what the fit against the pads changed, so a re-export can be checked.
fn report(lcsc_id: &str, choice: &crate::model_placement::Choice) {
    if choice.turned_by != 0.0 || choice.recentred {
        log::info!(
            "{lcsc_id}: 3D model moved onto its pads (turn {:.0} degrees, recentred: {}, miss {:.2} mm)",
            choice.turned_by,
            choice.recentred,
            choice.miss_mm
        );
    }
}

fn decrement(counter: &AtomicUsize) {
    let _ = counter.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
        Some(value.saturating_sub(1))
    });
}
