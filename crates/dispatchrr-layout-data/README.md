# dispatchrr-layout-data

This crate keeps the data of one layout in an [SQLite](https://sqlite.org/)
database. The database holds the facts that Dispatch-R needs and that
[JMRI](https://www.jmri.org/) does not save. The file is in the data folder of
Dispatch-R. Section 7 of
[record 0007](../../docs/architecture/0007-saving-changes-to-a-layout.md) lists
the contents of the database.

`LayoutDatabase::create` makes the database of a new layout.
`LayoutDatabase::open` opens a database that exists. Both bring the tables up to
date. If a newer Dispatch-R wrote the database, both functions return an error.
The tables stay as they were.

The caller chooses the path of the file. SQLite cannot keep a database safe on a
network share. If the path is on another computer, the caller warns a person.
SQLite opens the file itself, because it also makes and removes other files
beside the database.

On some network shares, SQLite's lock does not keep out a program on another
computer. Before the caller opens the database, the caller takes the data folder
with `RunningMark` from the `dispatchrr-server-shell` crate.

SQLite locks the file until the database is closed. If a second program opens
the database, that program gets the error `InUse`. While the database is open,
never read or copy its file with `std::fs`. On Linux and on a Mac, a program
loses the lock if it opens the same file in another way and then closes it ([How
To Corrupt An SQLite Database File](https://sqlite.org/howtocorrupt.html)).

`LayoutDatabase::save` saves a request in one step. The step saves the changes,
the new facts, and the save mark. If the step fails, nothing of the request is
saved.

`LayoutDatabase::changes_of` returns the changes of a saved request.
`SavedChange::undo` returns the values for a new request that undoes a change.
The caller checks and saves that request in the same way as every other request.
If a value was written to a decoder, the change cannot be undone. The caller
then refuses to undo it.

`LayoutDatabase::copy_into` copies the whole database into one file and gives
the copy a number. A newer copy always gets a higher number. The caller can
write the copy into the layout's folder.

The column `checksum` of each table holds the checksum of each row. SQLite
calculates the checksum when it writes the row. If you add a table, give the
table such a column too. Pass all the other columns to the function
`row_checksum`, in the same order as in the table. If you leave a column out of
that call, a test fails. If you write code that changes only a part of a row,
compare the checksum of that row first. The new checksum would otherwise hide
damage in the rest of the row. `LayoutDatabase::save` skips this check when it
stores the answer to a clash, because nobody needs the other value after the
answer. `LayoutDatabase::join` skips it too, because the caller first makes a
backup with `copy_into`, and `copy_into` checks every row.

`LayoutDatabase::open_copy` opens such a copy. The copy can be damaged, or come
from a stranger. The function compares the tables in the copy with the tables
that Dispatch-R makes. It then checks the whole file and the checksum of each
row. If the copy fails one of these checks, the function returns an error. The
function also changes the copy. The caller first brings the copy from the
layout's folder into the data folder.

`LayoutDatabase::compare` compares the database with the copy from the layout's
folder. The result shows whether the copy, the database, or both have changes
that the other lacks. The result also shows if a person may have put an older
version of the layout's folder back.

`LayoutDatabase::join` adds the changes from another install to the database.
The caller first makes a backup of both databases. The function takes a copy of
the other database. If both installs changed the same fact, the value from the
copy stays, and `LayoutDatabase::clashes` lists both values. If a person picks a
value, the caller saves a request that sets the fact. The fact is then off the
list.

After a join, the newest save mark comes from the other install. A person can
later put back a version of the layout's folder from before the join. That
version can have the same mark, and `compare` would not find out that the folder
is older. For this reason, the caller also gives `join` a request that has a new
save mark and no changes. If both databases had changes, `join` saves this
request and the changes from the other install in one transaction.

`LayoutDatabase::repair` adds the good rows of a damaged database to a good
copy. The function first deletes each row that has a wrong checksum, and each
row that belongs to a deleted request. It then calls `join`. If the function
deletes a row that the good copy does not have, it returns the name of the lost
value. If the structure of the file is damaged, or if a table has fewer rows
than its index, the function returns an error, and the good copy stays as it
was. The function cannot find an older page of the tables `fact` and `clash`.
The function changes the damaged file. The caller first makes a copy of that
file.

TODO: Before you add a second migration, change `LayoutDatabase::repair`. The
function refuses a damaged database that has the older tables.

TODO: Use this crate in the server. The server needs this crate to save a
change.

TODO: Repair the database if `copy_into` returns the error `Damaged` while
Dispatch-R runs. Without a repair, Dispatch-R writes no new copy. If the next
start then restores the older copy, every change since that copy is lost.

TODO: Save the file list of each save. If the power fails during a save,
Dispatch-R needs the list to finish the save. See section 2 of record 0007 for
the contents of the list.

TODO: Save the state of the layout. A layout can be handed over to another
program, checked out to another computer, or read-only. Dispatch-R must still
have this information after a restart. In each of these states, Dispatch-R must
not write to JMRI's files. If the layout is handed over, Dispatch-R writes
nothing at all to the layout's folder. Dispatch-R keeps each change in the
database until it can write to JMRI's files again. See sections 3 and 8 of
record 0007 for the rules.
