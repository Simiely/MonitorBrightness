//! Win32 硬件适配器：把 DDC / CCD 拓扑 / 显示模式接到 `Hardware` trait。

use std::collections::{BTreeMap, BTreeSet};

use mb_config::Config;
use mb_domain::slots::active_slot_dict;
use mb_domain::timeutil::slots_for_weekday;
use mb_domain::OpResult;
use mb_platform::ccd::TopologyRow;
use mb_platform::topology::{
    self, short_dev, topology_indices_for_anchors, topology_wanted_anchors, TopologyConfig,
};
use mb_platform::display_mode;
use mb_platform::{ccd, ddc};

#[derive(Debug, Default, Clone, Copy)]
pub struct Win32Hardware;

fn topo_config(cfg: &Config) -> TopologyConfig {
    TopologyConfig {
        monitor_anchors: cfg.monitor_anchors.clone(),
        monitor_positions: cfg
            .monitor_positions
            .iter()
            .map(|(k, v)| (k.clone(), (v[0] as i32, v[1] as i32, v[2] as i32, v[3] as i32)))
            .collect(),
        window_follow: cfg.window_follow,
    }
}

fn write_positions_back(cfg: &mut Config, tcfg: &TopologyConfig) {
    cfg.monitor_positions = tcfg
        .monitor_positions
        .iter()
        .map(|(k, v)| (k.clone(), [v.0 as i64, v.1 as i64, v.2 as i64, v.3 as i64]))
        .collect();
}

fn errors_to_op(errs: impl IntoIterator<Item = (i32, String)>) -> OpResult {
    OpResult {
        ok: Vec::new(),
        errs: errs.into_iter().collect(),
        restored: Vec::new(),
    }
}

fn current_level(cfg: &Config) -> u8 {
    let now = mb_platform::local_now();
    let slots = slots_for_weekday(&cfg.slots, now.weekday);
    active_slot_dict(&slots, now.minute_of_day())
        .map(|s| s.level)
        .unwrap_or(50)
}

fn vdd_anchors(rows: &[TopologyRow]) -> BTreeSet<String> {
    rows.iter()
        .filter(|r| r.vdd)
        .map(|r| r.anchor.clone())
        .collect()
}

impl Win32Hardware {
    /// 按指定接班主屏断开；`heir = None` 表示主屏未在目标里（与 trait `screen_off` 一致）。
    pub fn screen_off_with_heir(
        &self,
        cfg: &mut Config,
        targets: &[u32],
        heir: Option<&str>,
    ) -> OpResult {
        let mut tcfg = topo_config(cfg);
        let (ok, errs) = topology::topology_off(targets, Some(&mut tcfg), heir, false);
        write_positions_back(cfg, &tcfg);
        OpResult {
            ok,
            errs,
            restored: Vec::new(),
        }
    }

    fn resolve_targets_impl(&self, cfg: &Config) -> Vec<u32> {
        let anchors = &cfg.monitor_anchors;
        let ids = &cfg.monitor_ids;
        if !anchors.is_empty() || !ids.is_empty() {
            let targets = ddc::enumerate_targets();
            let by_dev: BTreeMap<String, u32> = targets
                .iter()
                .map(|t| (short_dev(&t.dev), t.index))
                .collect();
            let mut hit = BTreeSet::new();
            if !anchors.is_empty() {
                for r in ccd::ccd_probe_topology() {
                    if r.vdd || !anchors.contains(&r.anchor) {
                        continue;
                    }
                    let mut names = vec![short_dev(&r.gdi)];
                    names.extend(r.aliases.iter().map(|a| short_dev(a)));
                    for n in names {
                        if let Some(idx) = by_dev.get(&n) {
                            hit.insert(*idx);
                        }
                    }
                }
            }
            if hit.is_empty() && !ids.is_empty() {
                for id in ids {
                    if let Some(idx) = by_dev.get(&short_dev(id)) {
                        hit.insert(*idx);
                    }
                }
            }
            if !hit.is_empty() {
                return hit.into_iter().collect();
            }
        }
        cfg.monitors.clone()
    }
}

impl super::Hardware for Win32Hardware {
    fn set_brightness_many(&mut self, indices: &[u32], level: u8) -> OpResult {
        match ddc::set_brightness_many(indices, level) {
            Ok((ok, errs)) => OpResult {
                ok,
                errs: errs
                    .into_iter()
                    .map(|(i, e)| (i as i32, e))
                    .collect(),
                restored: Vec::new(),
            },
            Err(e) => errors_to_op([(-1, e)]),
        }
    }

    fn screen_off(&mut self, cfg: &mut Config, targets: &[u32]) -> OpResult {
        self.screen_off_with_heir(cfg, targets, None)
    }

    fn screen_on(&mut self, cfg: &Config, targets: &[u32]) -> OpResult {
        let tcfg = topo_config(cfg);
        let want = topology_wanted_anchors(&tcfg, None);
        let outcome = topology::topology_on(&want, Some(&tcfg), false);
        if !outcome.errs.is_empty() {
            return OpResult {
                ok: outcome.ok,
                errs: outcome.errs,
                restored: outcome.restored,
            };
        }
        let rows = ccd::ccd_probe_topology();
        let vdd = vdd_anchors(&rows);
        let phys_restored: Vec<String> = outcome
            .restored
            .iter()
            .filter(|a| !vdd.contains(*a))
            .cloned()
            .collect();
        let phys_want: Vec<String> = want.iter().filter(|a| !vdd.contains(*a)).cloned().collect();
        let mut write_to: BTreeSet<u32> =
            topology::normalize_indices(targets).into_iter().collect();
        write_to.extend(topology_indices_for_anchors(&phys_restored, false));
        if write_to.is_empty() {
            write_to.extend(topology_indices_for_anchors(&phys_want, false));
        }
        if write_to.is_empty() {
            let active: Vec<String> = rows
                .iter()
                .filter(|r| r.active && !r.vdd)
                .map(|r| r.anchor.clone())
                .collect();
            write_to.extend(topology_indices_for_anchors(&active, false));
        }
        if write_to.is_empty() {
            return OpResult {
                ok: outcome.ok,
                errs: vec![(-1, "没有可点亮的显示器".to_string())],
                restored: outcome.restored,
            };
        }
        let ids: Vec<u32> = write_to.into_iter().collect();
        let level = current_level(cfg);
        let mut result = OpResult {
            ok: outcome.ok,
            errs: outcome.errs,
            restored: outcome.restored,
        };
        match ddc::set_brightness_many(&ids, level) {
            Ok((ok, errs)) => {
                result.ok.extend(ok);
                result.errs.extend(errs.into_iter().map(|(i, e)| (i as i32, e)));
            }
            Err(e) => result.errs.push((-1, e)),
        }
        result
    }

    fn set_refresh(&mut self, indices: &[u32], hz: u32) -> OpResult {
        let targets = ddc::enumerate_targets();
        if targets.is_empty() {
            return errors_to_op([(-1, ddc::NO_MONITOR_MSG.to_string())]);
        }
        let (picked, bad) = ddc::select_targets(&targets, indices);
        let mut result = OpResult::default();
        result.errs.extend(bad.into_iter().map(|(i, e)| (i as i32, e)));
        for t in picked {
            let (ok, msg, _actual) = display_mode::set_refresh(&t.dev, hz as i32);
            if ok {
                result.ok.push(t.index);
            } else {
                result.errs.push((t.index as i32, msg));
            }
        }
        result
    }

    fn resolve_targets(&mut self, cfg: &Config) -> Vec<u32> {
        self.resolve_targets_impl(cfg)
    }

    fn screen_status(&mut self, cfg: &Config) -> Option<(String, String)> {
        let tcfg = topo_config(cfg);
        let v = topology::screen_verdict(&tcfg);
        Some((v.text, v.detail))
    }
}
