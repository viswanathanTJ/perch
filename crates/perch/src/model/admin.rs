//! Laying what `perch-admin` read over what the service could: the numbers of other users'
//! processes, which are shown and never acted on.
use perch_proto::{AdminReading, AppList, ProcId};
use std::collections::HashMap;

pub fn overlay(apps: &mut AppList, reading: &AdminReading) {
    // A `ProcId` carries the start time, so a reused PID takes nothing from the old one.
    let read: HashMap<ProcId, _> = reading.processes.iter().map(|p| (p.id, p)).collect();
    for process in apps.apps.iter_mut().flat_map(|a| &mut a.processes) {
        if let Some(read) = read.get(&process.id) {
            process.rss = read.rss;
            process.swap = read.swap;
            process.io = Some(read.io);
            process.net = Some(read.net);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::{fixtures, AdminProcess, ProcIo, ProcNet};

    #[test]
    fn only_the_very_process_that_was_read_gets_its_numbers() {
        let mut apps = fixtures::apps();
        let id = apps.apps[0].processes[0].id;
        let reused = ProcId {
            start: id.start + 1,
            ..id
        };
        let read = |id, rss| AdminProcess {
            id,
            rss,
            swap: 2,
            io: ProcIo::default(),
            net: ProcNet::default(),
        };
        let before = apps.clone();
        let mut reading = AdminReading {
            processes: vec![read(reused, 7)],
            ..Default::default()
        };
        overlay(&mut apps, &reading);
        assert_eq!(apps, before);

        reading.processes = vec![read(id, 7)];
        overlay(&mut apps, &reading);
        let process = &apps.apps[0].processes[0];
        assert_eq!((process.rss, process.swap), (7, 2));
        assert_eq!(process.io, Some(ProcIo::default()));
    }
}
