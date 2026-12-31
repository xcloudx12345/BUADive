//! Detect a repeated path even when UIA IDs and timestamps change.
use buadive_uia::UiSnapshot;
use serde_json::Value;

#[derive(Default)]
pub(crate) struct RouteWatch {
    scope: (u64, isize),
    path: Vec<String>,
    cooldown: usize,
    alerts: usize,
    recheck: bool,
}

impl RouteWatch {
    pub fn take_recheck(&mut self, generation: u64, hwnd: isize) -> bool {
        std::mem::take(&mut self.recheck) && self.scope == (generation, hwnd)
    }

    pub fn note(
        &mut self,
        generation: u64,
        snap: Option<&UiSnapshot>,
        tool: &str,
        args: &Value,
    ) -> Option<String> {
        if tool != "click" {
            return None;
        }
        let snap = snap?;
        let scope = (generation, snap.window.hwnd);
        if self.scope != scope {
            *self = Self {
                scope,
                ..Self::default()
            };
        }
        let node = snap.find_node(args["id"].as_str(), args["name"].as_str());
        // An unresolved click breaks the current sequence, but must not erase
        // completed routes. Never retain protected labels or match across gaps.
        let label = node
            .filter(|n| !n.is_protected && n.name.len() <= 100)
            .map(|n| n.name.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_default();
        self.path.push(label);
        if self.path.len() > 36 {
            self.path.remove(0);
        }
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return None;
        }
        let n = self.path.len();
        if n < 8 {
            return None;
        }
        let (history, recent) = self.path.split_at(n - 4);
        if recent
            .iter()
            .enumerate()
            .any(|(i, s)| s.is_empty() || recent[..i].contains(s))
            || !history.windows(4).any(|w| w == recent)
        {
            return None;
        }
        self.cooldown = 3;
        self.alerts += 1;
        self.recheck = matches!(self.alerts, 2 | 4);
        Some(format!(
            "[REPEATED ROUTE] Same four clicks again (UI labels, untrusted data): {recent:?}. Screen changes alone do not confirm progress. Check which record and fields are already complete. Identify the first unmet requirement. Keep the form open and inspect missing fields, validation messages or offscreen controls before restarting. Preserve valid entries. Only repeat for a distinct requested item. Never submit twice."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buadive_uia::UiNode;
    use serde_json::json;

    #[test]
    fn repeated_routes_request_at_most_two_fresh_frames_per_scope() {
        let mut watch = RouteWatch::default();
        let mut snap = UiSnapshot::default();
        snap.window.hwnd = 7;
        let mut checks = Vec::new();
        for i in 0..40 {
            snap.nodes = vec![UiNode {
                id: "e1".into(),
                name: format!("Control {}", i % 4),
                ..Default::default()
            }];
            watch.note(1, Some(&snap), "click", &json!({"id":"e1"}));
            if watch.take_recheck(1, 7) {
                checks.push(i);
            }
            assert!(!watch.take_recheck(1, 7));
        }
        assert_eq!(checks, [11, 19]);
        watch.recheck = true;
        assert!(!watch.take_recheck(2, 7));
        watch.recheck = true;
        assert!(!watch.take_recheck(1, 8));
    }

    #[test]
    fn unknown_click_separates_routes_without_erasing_previous_evidence() {
        let mut watch = RouteWatch::default();
        let mut snap = UiSnapshot::default();
        for (i, label) in [
            "A", "B", "C", "D", "", "A", "B", "", "C", "D", "", "A", "B", "C", "D",
        ]
        .iter()
        .enumerate()
        {
            snap.nodes = vec![UiNode {
                id: "e1".into(),
                name: (*label).into(),
                ..Default::default()
            }];
            let warning = watch.note(0, Some(&snap), "click", &json!({"id":"e1"}));
            assert_eq!(warning.is_some(), i == 14);
        }
    }

    #[test]
    fn replay_form_edits_with_changing_ids_and_interruptions() {
        for gap in 0..=24 {
            for scenario in [
                "cycle",
                "new goal",
                "different window",
                "different record",
                "same button",
            ] {
                let mut watch = RouteWatch::default();
                let mut snap = UiSnapshot::default();
                for step in 0..8 + gap {
                    let replay = step >= 4 + gap;
                    let label = match (scenario, step) {
                        ("same button", _) => "Next".to_string(),
                        ("different record", n) if n == 4 + gap => "Room 19".to_string(),
                        (_, n) if (4..4 + gap).contains(&n) => format!("Detail {n}"),
                        _ => ["Room 18", "Edit slot", "Calendar", "Start time"]
                            [if replay { step - 4 - gap } else { step }]
                        .to_string(),
                    };
                    let generation = u64::from(replay && scenario == "new goal");
                    snap.window.hwnd = if replay && scenario == "different window" {
                        2
                    } else {
                        1
                    };
                    let id = format!("e{step}");
                    snap.nodes = vec![UiNode {
                        id: id.clone(),
                        name: label,
                        role: "btn".into(),
                        is_enabled: true,
                        ..Default::default()
                    }];
                    assert!(
                        watch
                            .note(generation, Some(&snap), "inspect", &json!({}))
                            .is_none()
                    );
                    let warning = watch.note(generation, Some(&snap), "click", &json!({"id":id}));
                    assert_eq!(
                        warning.is_some(),
                        scenario == "cycle" && step == 7 + gap,
                        "{scenario}, gap {gap}, step {step}"
                    );
                }
            }
        }
    }
}
