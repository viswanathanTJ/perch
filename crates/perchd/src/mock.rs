use crate::backend::Backend;
use perch_proto::*;
use std::sync::Mutex;

#[derive(Default)]
pub struct Mock {
    awake: Mutex<Option<Awake>>,
    config: Mutex<Config>,
}

impl Backend for Mock {
    fn totals(&self) -> Totals {
        Totals {
            awake: *self.awake.lock().unwrap(),
            ..fixtures::totals()
        }
    }
    fn apps(&self) -> AppList {
        fixtures::apps()
    }
    fn net_apps(&self) -> NetApps {
        fixtures::net_apps()
    }
    fn hardware(&self) -> Hardware {
        fixtures::hardware()
    }
    fn history(&self, range: Range) -> serde_json::Result<String> {
        serde_json::to_string(&fixtures::history(range))
    }
    fn idle(&self) -> IdleList {
        fixtures::idle()
    }
    fn stop(&self, ids: &[ProcId]) -> Vec<StopResult> {
        ids.iter()
            .map(|&id| StopResult {
                id,
                outcome: StopOutcome::Signalled,
            })
            .collect()
    }
    fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }
    fn set_config(&self, config: Config) -> Result<(), String> {
        *self.config.lock().unwrap() = config;
        Ok(())
    }
    fn set_awake(&self, request: Option<AwakeRequest>) -> Result<(), String> {
        *self.awake.lock().unwrap() = request.map(|r| Awake {
            until: r.minutes.map(|m| 1_800_000_000 + u64::from(m) * 60),
            screen: r.screen,
        });
        Ok(())
    }
    fn set_windows(&self, _pids: Vec<u32>) {}
}
