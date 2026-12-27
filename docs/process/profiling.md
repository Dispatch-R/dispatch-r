# Find slow code

If a page or the server feels slow, use markers to find out where the time goes.
A marker measures one function. On the page, you see how often the program calls
the function and how much time all the calls take. A function that takes 1
millisecond looks fast. If the program calls it 18,000 times, the calls take 18
seconds.

The normal web page has no markers. You build a special page to see them.

## Measure the web page

1. Delete `crates/dispatchrr-web/dist` and `target/dx` if they exist. Then build
   the page and the server with markers. This page also keeps the names of the
   functions. Run these commands in the top folder of the repository.

   ```sh
   dx bundle --package dispatchrr-web --profile web-page --keep-names --features markers --out-dir crates/dispatchrr-web/dist
   cargo build --release --package dispatchrr-server --features markers
   ```

2. Start the server. See [the install guide](../install.md) for the settings.
3. Open the page in a browser. Then repeat the action that felt slow.
4. Open the browser's console and paste this code. For each marker, the
   console shows the number of calls and the total time in milliseconds. The
   totals cover everything since you opened the page. To start again from zero,
   run `performance.clearMeasures()`. If one marked function calls another, the
   time of the first includes the time of the second.

   ```js
   const totals = {};

   for (const { name, duration } of performance.getEntriesByType("measure")) {
     const marker = name.split(" ")[0];
     totals[marker] ??= { calls: 0, milliseconds: 0 };
     totals[marker].calls += 1;
     totals[marker].milliseconds += duration;
   }

   console.table(totals);
   ```

5. To see what happens inside a marked function, record the page with the
   browser's profiler. The markers are in the recording next to the names of the
   functions.

When you are done, delete `crates/dispatchrr-web/dist` and `target/dx`. Then
build the program again. See [the install guide](../install.md) for the
commands. If you keep the two folders, the next server that you build contains
the page with markers.

## Measure the server

The server that you built in step 1 writes a line in its log each time a marked
function ends. The line shows the name of the function. After `time.busy`, it
shows the time that the function took.

The log does not add up the times. If the server calls a function many times,
use [samply](https://github.com/mstange/samply) to see how much time each
function takes in all:

```sh
samply record target/release/dispatchrr-server DATA_FOLDER
```

Replace `DATA_FOLDER` with the path of your data folder. When you stop the
server, samply opens the result in a browser.

## Add a marker

Put this line above a function that you think is slow:

```rust
#[tracing::instrument(level = "trace", skip_all)]
```

If the crate does not use [tracing](https://github.com/tokio-rs/tracing) yet,
add `tracing` to its `Cargo.toml` with the feature `attributes`.

The page shows markers only from crates whose names start with `dispatchrr`. For
any other crate, add its name to `is_ours` in
`crates/dispatchrr-web/src/main.rs`.

A marker adds a few microseconds to each call. If the function itself takes only
a few microseconds, mark the function that calls it instead.
