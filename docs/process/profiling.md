# Find slow code

Sometimes the web page or the server is slow. To make it faster, you first have
to find the function that slows it down. That function can be hard to spot. A
function that takes 1 millisecond looks fast. If the program calls the function
18,000 times, those calls take 18 seconds.

Markers help you find the slow function. Each marker measures one function. For
a function of the web page, you see the number of calls and the total time of
those calls. For a function of the server, you see how long each call took.

The program that people use does not show the markers. To see them, you build a
special version of the program.

## Measure the web page

1. Delete `crates/dispatchrr-web/dist` and `target/dx` if they exist. Then build
   the page and the server with markers. The option `--keep-names` lets the
   browser's profiler show the names of the functions. Run these commands in the
   top folder of the repository.

   ```sh
   dx bundle --package dispatchrr-web --profile web-page --keep-names --features markers --out-dir crates/dispatchrr-web/dist
   cargo build --release --package dispatchrr-server --features markers
   ```

2. Start the server. See [the install guide](../install.md) for the settings.
3. Open the page in a browser. Then repeat the action that felt slow.
4. Open the browser's console and paste this code. For each marker, the console
   shows the number of calls and the total time in milliseconds. The totals
   cover everything since you opened the page. To start again from zero, run
   `performance.clearMeasures()`. A marked function can call another marked
   function. The console then counts the time of the inner call in both totals.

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
function ends. The line shows the name of the function. The number beside
`time.busy` is the time that the function took.

The log does not add up the times. If the server calls a function many times,
use [samply](https://github.com/mstange/samply) to see the total time of each
function:

```sh
samply record target/release/dispatchrr-server DATA_FOLDER
```

Replace `DATA_FOLDER` with the path of your data folder. When you stop the
server, samply opens the result in a browser.

The compiler can merge a function into the function that calls it. The recording
then has no entry for the merged function, and its time belongs to the function
that calls it. The log still shows the time of each call.

## Add a marker

Put this line above a function that you think is slow:

```rust
#[tracing::instrument(level = "trace", skip_all)]
```

If the crate does not use [tracing](https://github.com/tokio-rs/tracing) yet,
add `tracing` to its `Cargo.toml` with the feature `attributes`.

Choose a function that is not `async`. An `async` function can pause many times
in one call. Each time the function continues, the page counts one more call.

If the name of the crate does not start with `dispatchrr`, change the condition
`is_ours` in `crates/dispatchrr-web/src/main.rs` so that it is also true for
that crate. In the condition, write `_` for each `-` in the name. For example,
write `alias_search` for the crate `alias-search`. The page then shows the
markers of that crate.

A marker adds a few microseconds to each call. If the function itself takes only
a few microseconds, the marker makes the function look much slower than it is.
For such a short function, put the marker on the function that calls it.
