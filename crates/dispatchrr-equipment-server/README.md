# dispatchrr-equipment-server

This crate gives the Dispatch-R server a list of the cars and locomotives on a
layout. When you install Dispatch-R, you confirm a few settings, such as which
tracks belong to your repair shop. This crate also reads those settings. See
[record 0005](../../docs/architecture/0005-inventory.md) for the design and an
example of the settings file.

`apply_changes` works out what a request to add or change a car does to the
layout. The function returns the new values. If another item has the same road
and number, the new values include a copy number, such as the `-2` in `3150-2`.
If the request changes nothing, the function returns `Unchanged`. If a change
cannot be made, the function returns the reason. For example, the program that
saves the layout may not accept a value. The function saves nothing. See [record
0012](../../docs/architecture/0012-the-public-interface.md) for the rules.

TODO: Use `apply_changes` in the server. The server needs this function to let a
person add a car.

`with_saved_changes` shows the saved changes on top of the values from the
layout's files.

[toml](https://crates.io/crates/toml) reads the settings file. We also looked at
two other crates. [basic-toml](https://crates.io/crates/basic-toml) is no longer
maintained. [toml_edit](https://crates.io/crates/toml_edit) is for programs that
change a TOML file and want to keep its formatting. Dispatch-R only reads the
settings file, so toml is enough.
