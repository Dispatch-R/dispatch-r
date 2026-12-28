# dispatchrr-jmri-storage

This crate connects Dispatch-R to [JMRI](https://www.jmri.org/). The crate finds
the files of a JMRI profile, and `jmri-records` reads the locations, cars,
locomotives, and roster in those files. This crate then turns them into the
records that Dispatch-R uses. If a person adds or changes a car, this crate also
finds the values that JMRI does not accept, such as a road number that is too
long. See
[record 0006](../../docs/architecture/0006-reading-and-saving-a-layout.md) for
the design.

The JMRI project did not make this crate. JMRI® is a registered trademark of the
JMRI project.
