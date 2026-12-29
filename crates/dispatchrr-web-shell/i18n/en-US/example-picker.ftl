### The picker example shows the words in this file.

# The heading of the page.
example-picker = Lists of choices

# The names of the three lists. A road is a railroad company. The second list
# has the tracks of a yard. The third list has the places where a person keeps
# cars.
example-road = Road
example-track = Track
example-kept-at = Kept at

# Screen readers announce these names for the text fields above the lists. Say
# what a person can find in the list.
example-find-road = Find a road
example-find-track = Find a track
example-find-place = Find a place

# These messages are below a long list. $count is the number of matching choices
# that the list leaves out.
example-more-roads =
    { $count ->
        [one] { $count } more road
       *[other] { $count } more roads
    }
example-more-tracks =
    { $count ->
        [one] { $count } more track
       *[other] { $count } more tracks
    }
example-more-places =
    { $count ->
        [one] { $count } more place
       *[other] { $count } more places
    }

# If no choice matches the typed words, people see one of these messages.
example-no-road-matches = No road matches.
example-no-track-matches = No track matches.
example-no-place-matches = No place matches.
