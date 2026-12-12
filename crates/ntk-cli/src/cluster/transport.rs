use super::*;
use ntk_adapters::batch::BatchSolver;
use ntk_core::Solver;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub version: String,
    pub token: String,
    pub key: String,
    pub task: Task,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum Frame {
    Pulse {
        token: String,
        pid: u32,
    },
    Done {
        token: String,
        key: String,
        output: Value,
        digest: String,
    },
    Failed {
        token: String,
        message: String,
    },
}

fn packet(reader: &mut impl BufRead) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let n = reader.take(MAX_PACKET + 1).read_until(b'\n', &mut buf)?;
    ensure!(
        n > 0 && n as u64 <= MAX_PACKET && buf.last() == Some(&b'\n'),
        "disconnected worker or oversized packet"
    );
    Ok(buf)
}

fn send(mut out: impl Write, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!((bytes.len() as u64) < MAX_PACKET, "oversized worker packet");
    out.write_all(&bytes)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

fn execute(task: Task, stop: Arc<AtomicBool>) -> Result<Value> {
    let workspace =
        std::env::temp_dir().join(format!("ntk-worker-{:032x}", rand::random::<u128>()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&workspace)?;
    }
    #[cfg(not(unix))]
    fs::create_dir(&workspace)?;
    let result = (|| -> Result<Value> {
        match task {
            Task::Study { job } => {
                let (report, complete) = ntk_studies::execute(job, &workspace, None, stop)?;
                ensure!(complete, "worker study did not meet stopping criteria");
                Ok(report)
            }
            Task::Solver {
                profile,
                identity,
                parameters,
            } => {
                let root = std::env::var_os("NTK_WORKER_PROFILES")
                    .context("worker has no solver registry")?;
                let path = Path::new(&root).join(format!("{profile}.json"));
                let mut solver = BatchSolver::open(&path, &workspace, stop)?;
                ensure!(
                    solver.identity() == identity,
                    "registered solver identity changed"
                );
                let request = solver.request(parameters)?;
                Ok(serde_json::to_value(solver.evaluate(&request)?)?)
            }
        }
    })();
    // Only the fresh private directory created above is eligible for cleanup.
    if fs::remove_dir_all(&workspace).is_err() {
        eprintln!("worker retained {}", workspace.display());
    }
    result
}

pub(super) fn worker() -> Result<()> {
    let request: Request = serde_json::from_slice(&packet(&mut std::io::stdin().lock())?)?;
    ensure!(
        request.version == VERSION && request.key == request.task.key()? && simple(&request.token),
        "invalid worker request or NTK version"
    );
    request.task.validate()?;
    let stop = Arc::new(AtomicBool::new(false));
    let disconnected = stop.clone();
    thread::spawn(move || {
        let _ = std::io::stdin().read(&mut [0u8]);
        disconnected.store(true, Ordering::Relaxed);
    });
    let signal = stop.clone();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(execute(request.task, signal));
    });
    let token = request.token;
    loop {
        let pulse = Frame::Pulse {
            token: token.clone(),
            pid: std::process::id(),
        };
        if let Err(e) = send(std::io::stdout().lock(), &pulse) {
            stop.store(true, Ordering::Relaxed);
            let _ = rx.recv_timeout(Duration::from_secs(2));
            return Err(e);
        }
        let result = match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(v) => v,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(e) => return Err(e.into()),
        };
        let frame = match result {
            Ok(output) => Frame::Done {
                token,
                key: request.key,
                digest: hash(&output)?,
                output,
            },
            Err(e) => Frame::Failed {
                token,
                message: format!("{e:#}"),
            },
        };
        return send(std::io::stdout().lock(), &frame);
    }
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        self.0.stdin.take();
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        for _ in 0..50 {
            if self.0.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(w: &Worker, config: Option<&Path>) -> Result<Command> {
    let mut cmd = match &w.transport {
        Transport::Local => Command::new(std::env::current_exe()?),
        Transport::Ssh { host } => {
            let mut cmd = Command::new("ssh");
            if let Some(path) = config {
                cmd.arg("-F").arg(path);
            }
            cmd.args([
                "-T",
                "-oBatchMode=yes",
                "-oPreferredAuthentications=publickey",
                "-oStrictHostKeyChecking=yes",
                "-oForwardAgent=no",
                "-oClearAllForwardings=yes",
                "-oConnectTimeout=10",
                "--",
                host,
                "ntk-cli",
            ]);
            cmd
        }
        Transport::Podman { image } => {
            let mut cmd = Command::new("podman");
            cmd.args([
                "run",
                "--rm",
                "-i",
                "--pull=never",
                "--network=none",
                "--cap-drop=ALL",
                "--security-opt=no-new-privileges",
            ])
            .arg(format!("--cpus={}", w.resources.cpu))
            .arg(format!("--memory={}m", w.resources.ram_mib))
            .arg(image);
            cmd
        }
    };
    cmd.args(["cluster", "worker"]);
    Ok(cmd)
}

pub(super) struct Lease {
    pub worker: Worker,
    pub config: Option<PathBuf>,
    pub request: Request,
    pub lease: Duration,
    pub timeout: Duration,
    pub cancel: Arc<AtomicBool>,
}

impl Lease {
    pub fn run(self, mut on_pulse: impl FnMut(u32)) -> Result<Value> {
        let mut cmd = command(&self.worker, self.config.as_deref())?;
        let mut child = Process(cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?);
        let mut reader = BufReader::new(child.0.stdout.take().context("missing stdout")?);
        let (tx, rx) = mpsc::sync_channel(2);
        thread::spawn(move || loop {
            let frame = packet(&mut reader).and_then(|b| Ok(serde_json::from_slice::<Frame>(&b)?));
            let done = !matches!(frame, Ok(Frame::Pulse { .. }));
            if tx.send(frame).is_err() || done {
                break;
            }
        });
        let mut input = child.0.stdin.take().context("missing stdin")?;
        let token = self.request.token.clone();
        let key = self.request.key.clone();
        let (ready, keep) = mpsc::channel();
        thread::spawn(move || {
            if send(&mut input, &self.request).is_ok() {
                let _ = ready.send(input);
            }
        });
        let start = Instant::now();
        let mut last = start;
        loop {
            if child.0.stdin.is_none() {
                child.0.stdin = keep.try_recv().ok();
            }
            ensure!(!self.cancel.load(Ordering::Relaxed), "cancelled");
            ensure!(
                last.elapsed() < self.lease && start.elapsed() < self.timeout,
                "worker lease or deadline expired"
            );
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(frame) => match frame? {
                    Frame::Pulse { token: t, pid } if t == token => {
                        last = Instant::now();
                        on_pulse(pid);
                    }
                    Frame::Done {
                        token: t,
                        key: k,
                        output,
                        digest,
                    } if t == token && k == key => {
                        ensure!(hash(&output)? == digest, "result digest mismatch");
                        return Ok(output);
                    }
                    Frame::Failed { token: t, message } if t == token => {
                        bail!("worker rejected job: {message}")
                    }
                    _ => bail!("stale or foreign response"),
                },
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(e) => return Err(e.into()),
            }
        }
    }
}
