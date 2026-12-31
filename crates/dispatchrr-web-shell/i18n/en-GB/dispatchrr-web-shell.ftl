### This file has the text for the first page and for the frame that surrounds
### each screen.

# The name of the program. People see the name at the top of every page, in the
# browser's tab, and in bookmarks.
web-shell-page-title = Dispatch-R

# The heading of the first page. The link to that page in the list of jobs has
# the same name.
web-shell-home = Home

# People see this on the first page when no screens are installed.
web-shell-no-screens = No screens are installed.

# People see the next three messages when a web address asks for a page that does
# not exist. The browser's tab shows the first message as its title.
web-shell-no-such-view-title = Page not found - Dispatch-R
web-shell-no-such-view = There is no page at this address.
web-shell-go-home = Go to Home

# Dispatch-R saves each change on its own computer. It then copies the change into
# the layout's folder. The screen calls that copy a backup. If backups fail, the
# page shows one of the next two texts and then "See why". $time is a time of
# day, such as 09:42. If the last backup is not from today, $time is a day, such
# as Thu, 26 Nov. The second text is for a layout that has never had a backup.
web-shell-backup-since = No backup since { $time }
web-shell-backup-none = No backup yet
web-shell-backup-see-why = See why

# "See why" opens a message with one of these titles.
web-shell-backup-title = Changes since { $time } have no backup
web-shell-backup-title-none = This layout has no backup yet

# The message starts with one of these sentences. "They" stands for the changes
# in the title. The second sentence is for a layout that has never had a backup.
web-shell-backup-saved = They are saved.
web-shell-backup-saved-none = Your changes are saved.

# The message then gives the reason.
web-shell-backup-folder-full = The disk with the layout's folder is full. Make room on that disk.
web-shell-backup-no-folder = Dispatch-R can't open the layout's folder. Check that its drive or shared folder is connected.
web-shell-backup-no-permission = Dispatch-R isn't allowed to write in the layout's folder. Change that folder's permissions.
web-shell-backup-computer-full = The disk of the computer that runs Dispatch-R is full. Make room on that disk.
web-shell-backup-failed = The backup failed. Dispatch-R's log says why.

# This button closes the message.
web-shell-backup-close = Close message

# Screen readers announce this when backups work again.
web-shell-backup-works = Every change has a backup.

# The first link on every page. With this link, keyboard users can skip the list
# of jobs.
web-shell-skip = Skip to the main content

# Screen readers announce this name for the list of jobs. On a phone, screen
# readers announce the same name for the bar along the bottom of the screen.
web-shell-jobs = Jobs

# The list of jobs has three groups. A job is something that a person does with
# Dispatch-R, such as driving a train.
web-shell-run-trains = Run trains
web-shell-plan-and-build = Plan and build
web-shell-behind-the-scenes = Behind the scenes

# The bar along the bottom of a phone's screen has room for only a few jobs. This
# button opens a list of the rest. The button shows the word "More". When the
# list opens, screen readers announce its name, "More jobs".
web-shell-more = More
web-shell-more-jobs = More jobs

# This button is in the top bar of every page. People click the button to change
# their own settings. The button and the panel that it opens have the same name.
web-shell-your-settings = Your settings

# This heading is in the settings panel, above the list of looks. Each look
# has its own fonts, borders, and colours.
web-shell-look = Look

# This heading is in the settings panel, above the list of themes. A theme is a
# set of colours for the page.
web-shell-theme = Theme

# With this theme, the page uses the colours that the person's phone or computer
# asks for.
web-shell-theme-auto = Auto
web-shell-theme-light = Light
web-shell-theme-dark = Dark
web-shell-theme-contrast = High contrast

# A button in a form shows this hint until a person picks something from the
# button's list.
web-shell-choose = Choose…

# A long list has a text field above it. When a person types in the field, the
# list shows only the choices that match. This hint is inside the empty field.
web-shell-find-hint = Find…

# Every form has a Save button at the bottom. Some forms also have a Cancel
# button. If a person clicks "Cancel", the changes are not saved.
web-shell-save = Save
web-shell-cancel = Cancel

# The form shows this message beside the buttons until the save ends.
web-shell-saving = Saving…

# If a save fails without a reason, the form shows this message.
web-shell-save-failed = Your changes were not saved. Try again.
