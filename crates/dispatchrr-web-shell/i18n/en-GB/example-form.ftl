### The form_parts example shows the words in this file.

example-form-title = Parts of a form

# These are the names of the text fields.
example-form-road = Road
example-form-number = Number
example-form-description = Description
example-form-length = Length

# If a field is empty, the field shows its example.
example-form-road-hint = ATSF…
example-form-number-hint = 48210…
example-form-description-hint = Heritage unit…
example-form-length-hint = 50…

# Below the field for the length are buttons with common lengths. Screen readers
# announce the first text as the name of this group of buttons. $length is a
# number on a button, such as 50.
example-form-common-lengths = Common lengths
example-form-feet = { $length } ft

# A person picks the unit of the length. Only screen readers read the word
# "Unit".
example-form-unit = Unit
example-form-scale-feet = Scale feet
example-form-inches = Inches
example-form-cm = cm

# A person picks whether a car gets a label. After the words "Give it a label",
# the page shows the code of the label, such as 0048.
example-form-label = Label
example-form-new-label = Give it a label
example-form-no-label = No label yet

# If a person clicks Save while the road or the number is empty, the form shows
# the message for each empty field.
example-form-needs-road = Fill in the road.
example-form-needs-number = Fill in the number.

# These messages show below the title of the page.
example-form-saved =
    { $count ->
        [one] Saved once.
       *[other] Saved { $count } times.
    }
example-form-cancel = Cancelled.
