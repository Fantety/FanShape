use super::*;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Transaction {
    Checkpoint { tag: String },
    Rollback { tag: String },
    Undo {},
    Reset {},
}
impl<B: Backend> Session<B> {
    pub(super) fn publish(&mut self, active: Active) {
        self.remember();
        self.current = Some(active);
        self.revision += 1;
    }
    pub(super) fn remember(&mut self) {
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history
            .push_back(self.current.as_ref().map(|a| a.snapshot.clone()));
    }
    pub(super) fn transaction(&mut self, tx: Transaction) -> Result<Json> {
        use Transaction::*;
        let (action, target) = match &tx {
            Checkpoint { tag } => {
                if tag.is_empty()
                    || tag.len() > 128
                    || (self.tags.len() >= 64 && !self.tags.contains_key(tag))
                {
                    return Err(invalid("maximum 64 checkpoints, 1..128 bytes per tag"));
                }
                let snapshot = self
                    .current
                    .as_ref()
                    .ok_or_else(no_design)?
                    .snapshot
                    .clone();
                self.tags.insert(tag.clone(), snapshot);
                return Ok(json!({"checkpoint":tag}));
            }
            Rollback { tag } => (
                "rollback",
                Some(
                    self.tags
                        .get(tag)
                        .ok_or_else(|| invalid("unknown checkpoint"))?
                        .clone(),
                ),
            ),
            Undo {} => (
                "undo",
                self.history
                    .back()
                    .ok_or_else(|| invalid("undo stack empty"))?
                    .clone(),
            ),
            Reset {} => ("reset", None),
        };
        // Do not pop history or discard checkpoint/output state until replay succeeds.
        let current = match target {
            Some(snapshot) => {
                let report = snapshot.input.commit(&mut self.backend, false, false)?;
                Some(Active { snapshot, report })
            }
            None => {
                self.backend.request(Request::Clear)?.cleared()?;
                None
            }
        };
        match tx {
            Undo {} => {
                self.history.pop_back();
            }
            Reset {} => {
                self.outputs.clear();
                self.tags.clear();
                self.history.clear();
            }
            Rollback { .. } => self.remember(),
            Checkpoint { .. } => unreachable!("checkpoint never replays"),
        }
        self.current = current;
        self.revision += 1;
        let mut result = json!({"action":action,"active":self.current.is_some()});
        if let Some(active) = &self.current
            && !active.report.datum_warnings.is_empty()
        {
            result["datum_warnings"] = json!(active.report.datum_warnings);
        }
        Ok(result)
    }
}
