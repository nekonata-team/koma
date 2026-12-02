use std::fmt::Write;
use std::path::PathBuf;
use std::time::Instant;

use super::{KomaId, Rect};

const SAMPLE_COUNT: usize = 64;

pub(super) struct SheetDrawMetrics {
    output: PathBuf,
    pub(super) pending: bool,
    warmup: usize,
    samples: Vec<(u128, usize, usize)>,
}

impl SheetDrawMetrics {
    pub(super) fn from_env() -> Option<Self> {
        Some(Self {
            output: std::env::var_os("KOMA_PERF_SHEET_DRAW")?.into(),
            pending: false,
            warmup: 12,
            samples: Vec::with_capacity(SAMPLE_COUNT),
        })
    }

    pub(super) fn begin_draw(&mut self) -> Option<(Instant, usize)> {
        if !std::mem::take(&mut self.pending) {
            return None;
        }
        if self.warmup > 0 {
            self.warmup -= 1;
            return None;
        }
        Some((Instant::now(), 0))
    }

    pub(super) fn record(
        &mut self,
        (start, drawn): (Instant, usize),
        viewport: Rect,
        cards: &[(KomaId, Rect)],
    ) -> bool {
        let elapsed_ns = start.elapsed().as_nanos();
        let visible = cards
            .iter()
            .filter(|(_, rect)| viewport.intersects(*rect))
            .count();
        self.samples.push((elapsed_ns, visible, drawn));
        if self.samples.len() < SAMPLE_COUNT {
            return false;
        }
        let mut csv = String::from("draw_ns,visible,drawn\n");
        for (ns, visible, drawn) in &self.samples {
            let _ = writeln!(csv, "{ns},{visible},{drawn}");
        }
        if let Err(err) = std::fs::write(&self.output, csv) {
            eprintln!("[koma:perf] {}: {err}", self.output.display());
        }
        true
    }
}
