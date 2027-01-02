//! Runs the real server program in a test and reads its log.

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::timeout;

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

// A test waits at most this long for the server.
pub const LONGEST_WAIT: Duration = Duration::from_secs(15);

pub struct Server {
    pub program: Child,
    log: Lines<BufReader<ChildStdout>>,
}

// If a test picked the port, another test could take it before the server
// starts. With port 0, the server gets a free port.
pub fn write_install_settings(data_folder: &Path) -> TestResult {
    let layout_folder = data_folder.join("layout");
    let settings = format!(
        "port = 0\nown_addresses = ['trains.example']\nlayout_folder = '{}'",
        layout_folder.display()
    );
    fs::write(data_folder.join("install.toml"), settings)?;
    Ok(())
}

pub fn start(data_folder: &Path) -> TestResult<Server> {
    let mut program = Command::new(env!("CARGO_BIN_EXE_dispatchrr-server"))
        .arg(data_folder)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let output = program.stdout.take().ok_or("the server has no output")?;
    let log = BufReader::new(output).lines();
    Ok(Server { program, log })
}

impl Server {
    #[expect(
        clippy::print_stdout,
        reason = "if a test fails, Cargo shows what the server printed"
    )]
    pub async fn next_line(&mut self, longest_wait: Duration) -> TestResult<String> {
        let line = timeout(longest_wait, self.log.next_line()).await??;
        // You can look for this process ID in the system's log of crashes.
        let id = self.program.id();
        let line = line.ok_or_else(|| format!("the server stopped (process {id:?})"))?;
        println!("{line}");
        Ok(line)
    }

    pub async fn wait_for(&mut self, words: &str) -> TestResult<String> {
        self.wait_at_most(LONGEST_WAIT, words).await
    }

    pub async fn wait_at_most(
        &mut self,
        longest_wait: Duration,
        words: &str,
    ) -> TestResult<String> {
        loop {
            let line = self.next_line(longest_wait).await;
            let line = line.map_err(|problem| format!("waited for {words:?}: {problem}"))?;

            if line.contains(words) {
                return Ok(line);
            }
        }
    }
}
