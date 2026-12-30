# イポー // IPOH

A terminal app for tracking habits and money, taking notes and planning on kanban
boards. Your data stays in plain text files that you can sync with Git.

The original repository lives on [Tangled](https://tangled.org/stefs.tngl.sh/ipoh).
The one on [GitHub](https://github.com/offstef/ipoh) is a mirror of it.

![A tour of Ipoh in a terminal next to code: marking a habit, the money of a month
with budgets, putting money aside, the graph, finding a note with ctrl-p, a formatted
note, and moving a card on a kanban board](docs/demo.webp)

**Status:** early. Every screen works, but it has had little real use yet.

## Install

```sh
curl -fsSL https://tangled.org/stefs.tngl.sh/ipoh/raw/main/install.sh | sh
```

Or from GitHub:

```sh
curl -fsSL https://raw.githubusercontent.com/offstef/ipoh/main/install.sh | sh -s github
```

This puts `ipoh` in `~/.local/bin`, on Linux or a Mac with Apple silicon. On other
systems, such as Intel Macs, or if the download is missing, it builds Ipoh from source,
which needs Git and Rust. Run it again to update. From a copy of the code,
`cargo install --path .` works too.

Then run `ipoh`. The first time, it asks which habits you want, your currency and
the colors, or gets all of that from the repository of your other computer. You can
skip this and change everything later on the settings screen.

![The first questions: habits, currency and palette, above a preview](docs/images/setup.png)

You can also add things without opening the app:

```sh
ipoh spend 4.50 food Coffee
ipoh earn 1600 income Salary
ipoh save 50 Japan trip
ipoh done exercise
ipoh note "an idea"
ipoh sync
```

## Screens

The names, amounts and notes in these pictures are made up.

**習慣 Habits:** a grid per habit for each month, with streaks and weekly goals.

![Six habits in December, with the done days filled in](docs/images/habits.png)

**家計 Money:** what came in and went out, with budgets and entries that come every
month (`↻`), and goals to save up for.

![The entries of a month, what is left of each budget, two savings goals, and a chart of the total](docs/images/money.png)

**筆記 Notes:** Markdown files in folders, with `[[links]]` and the notes that link back.

![A formatted note with a checklist, a table and links, between the folders and the backlinks](docs/images/notes.png)

A journal note shows the habits and the money of its day.

![The note of a day, with its habits and spending in a panel beside it](docs/images/day.png)

When a week is over, a note to look back on it shows how it went.

![The review of a week, with its habits, spending and notes in a panel beside it](docs/images/review.png)

**図 Graph:** how the notes are linked.

![Notes drawn as dots, with lines for their links](docs/images/graph.png)

**看板 Kanban:** boards with your own columns, in workspaces such as personal and work.

![A board with four columns of cards, below the workspaces and their boards](docs/images/kanban.png)

**統計 Stats:** a year of habits, and the spending of each month.

![A year of habits as a heat map, above spending by month and completion](docs/images/stats.png)

**検索 Find:** `ctrl-p` on any screen, then a few letters.

![The finder over the notes, with a note and money entries that match](docs/images/find.png)

## Keys

Movement works as in Vim. A number repeats a motion, so `3j` moves three weeks
down. `esc` cancels a command you have started.

| Key | Everywhere |
| --- | --- |
| `L` `H`, or shift with the right or left arrow | next or previous screen |
| `3gt` | third screen; `gt` and `gT` work too |
| `J` `K`, shift with the up or down arrow, or `tab` | next or previous panel on the screen |
| `ctrl-p` | find a note, habit, entry, savings goal, card, board or setting by typing a few of its letters, and jump there |
| `?` | show every key, with those of the screen you are on first |
| `q` | quit |

The mouse works too. A click selects, and another click on the same thing opens
it, marks the day or changes the setting. Screens and the key hints at the bottom
can be clicked, and the wheel scrolls. To select text for copying, most terminals
want shift or option held down, since the app gets the mouse otherwise.

| Key | On the habit screen |
| --- | --- |
| `h` `j` `k` `l` or arrows | move by a day or a week |
| `w` `b` | next or previous Sunday |
| `0` `$` | first or last day of the week |
| `gg` `G` | first or last day of the month |
| `15G` | the 15th |
| `p` `n`, or `{` `}` | previous or next month |
| `t` | today |
| `space` | mark or unmark the day |

With a weekly goal, such as the gym three days a week, rest days do not end the
streak. It then counts the weeks that reached the goal, as in `4w`, and the grid
shows how many days are done that week. A week starts on Sunday. The settings
screen asks for the goal after the names of a habit.

The months of the year are above the grids, and on the money screen: click one, or turn the wheel over them.
The grids take as much of the window as they can, and `tab` goes through them all
when some do not fit.

| Key | On the money screen |
| --- | --- |
| `j` `k` `gg` `G` | move in the list |
| `p` `n`, or `{` `}` | previous or next month |
| `t` | this month |
| `a` | add an entry; start the amount with `+` for income |
| `e` or `enter` | edit the entry |
| `dd` | delete the entry |
| `u` | undo the last change, or redo it |
| `r` | what comes every month: `a` adds, `e` changes, `dd` stops one |
| `b` | budgets: `e` sets the most to spend on a category in a month |
| `s` | savings goals |
| `/` then `n` `N` | search in every month; `esc` ends it, so that `n` is the next month again |

A savings goal has a target and what you have put aside for it. Press `s`, then `a`
for a new goal, `enter` to put money aside and `-` to take some back. This is only
counted for the goal. It is not spending, and it changes neither your budgets nor the
total of the month. When you buy the thing, add that as an entry.

| Key | In the list of notes |
| --- | --- |
| `j` `k` `gg` `G` | move, which also shows the note |
| `l` or `enter` | go to the text, or open a folder |
| `h` | close the folder, or go up to it |
| `a` `A` | new note, new folder |
| `r` | rename or move the note, and update links to it |
| `dd` | delete the note, or an empty folder; `u` brings a note back |
| `t` | today's note in `journal` |
| `w` | the review of last week |
| `/` then `n` `N` | search names and text |

The text has the usual Vim commands: motions, `i` `a` `o`, `d` `c` `y` with a
motion, `p`, `v` `V`, `u` and `ctrl-r`. Since `J` changes panel, `gJ` joins lines. `space` checks a `- [ ]` box, and `enter`
follows a `[[link]]`, creating the note if needed. Notes save themselves when
you leave insert mode.

Notes show their Markdown formatted: headings, bold, lists, checkboxes, quotes,
links, tables and code. The line you are on shows it as typed, and so do the lines
you select. This is only how a note looks, and the file stays plain Markdown.
Click a box to check it, and click a link twice to follow it. Pictures are not
shown yet.

| Key | While typing a note |
| --- | --- |
| `[[` | suggest notes to link to |
| `#` | suggest tags you have used |
| `/` at the start of a line | insert a table, a block of code, a checkbox or today's date |
| up and down arrow, or `ctrl-n` `ctrl-p` | move in the suggestions |
| `enter` or `tab` | choose the suggestion; a click works too |
| `ctrl-e` | close the suggestions |
| `enter` | next item of a list, or next row of a table; on an empty one, end it |
| `tab` and `shift-tab` | next or previous cell of a table, or move a list item in or out |

Brackets and `**` close themselves, and a table lines up its columns as you type in it.

A note named after a day, such as `journal/2026-12-30`, shows the habits and the
money of that day next to it. Go there with `J`, or click: `space` marks a habit,
and `enter` shows the line on its own screen. This is not written into the note.

When a week is over, Ipoh makes a note for it in `reviews`, with headings to write
under. Next to it are the habits of that week with their streaks, what you spent and
what was left of each budget, and the notes you wrote. As with a day, these are not
in the note, until you press `a` there to add them. A note that exists is never
replaced, and one that you delete does not come back. You can turn this off on the
settings screen, with `weekly_review`. Update Ipoh on all your computers before that,
since older versions stop at a setting they do not know.

| Key | On the graph screen |
| --- | --- |
| `h` `j` `k` `l` | move to the closest note that way |
| `enter` | open the note |
| `f` | show one folder, the next one, or all |
| `+` `-` | zoom |
| `/` then `n` `N` | search names |

| Key | On the kanban screen |
| --- | --- |
| `h` `l` `j` `k` | move between columns and cards |
| `p` `n` | previous or next board |
| `{` `}` | previous or next workspace |
| `a` `A` | new card, new column |
| `enter` | open the card; `e` also starts a new line at its end |
| `r` | change the title |
| `<` `>` | move the card to the column before or after |
| `m` | pick up the card: `h` `j` `k` `l` move it, `enter` puts it down, `esc` puts it back |
| `dd` | delete the card |
| `u` | undo the last change, or redo it |
| `b` | arrange the workspaces, boards and columns |

You can also drag a card with the mouse. An open card is edited like a note: the
first line is its title, and `esc` saves and closes it. A card shows how many of its
`- [ ]` boxes are checked.

It starts with a personal and a work workspace, and you can change everything in the
list that `b` opens. `a` adds one after the selected line, `A` adds a board to a
workspace or a column to a board, `r` renames, `<` `>` move it up or down, and `dd`
removes it. A column has to be empty first, and removing cards along with a board asks you.
Habits, money and notes are the same in every workspace.

| Key | On the other screens |
| --- | --- |
| `{` `}` | stats: previous or next year |
| `tab` | stats: one habit in the year, or all |
| `e` or `enter` | settings: change the selected one, or switch it on or off |
| `a` | settings: add a habit, or a palette from the colors panel |
| `u` | settings: undo the last change |
| `dd` | settings: remove the habit, but keep its days |
| `E` | settings: open the file of the setting in `$EDITOR` |
| `s` | sync: sync now |
| `e` | sync: set the address of the repository |

## Configure

Change what you like on the settings screen, including your habits. Changes work
at once and go to one of two files, where your comments stay:

- `settings.toml` in your data folder has your habits, budgets, colors and other
  preferences, and syncs with your data.
- `~/.config/ipoh/config.toml` has `data_dir` and `auto_sync`, which are only for
  this computer.

You can also edit them yourself, with `E` on the settings screen:
`config.example.toml` shows every key. Without these files, the defaults are used.

Until version 0.0.3, all settings were in `config.toml`. Ipoh moves them the next
time it starts, and keeps the old file as `config.toml.old`. Any other setting that
you write in `config.toml` moves too.

Budgets are amounts for a month. The bar of a category on the money screen then
shows how much of its budget is left. You can set them there with `b`, or write
them in `settings.toml`:

```toml
[budgets]
food = 400
leisure = 80.50
```

The `palette` setting has built-in colors: orange, phosphor, neon, sakura,
crimson, ice, mono and paper. Moving through the list shows each one, and
`enter` keeps it.

To make your own, press `a` in that list or in the colors panel and type a name.
The new palette starts with the colors on screen, is saved in `settings.toml`
under `[palettes.<name>]`, and joins the list. Changing a color such as `accent`
then changes your palette. With a built-in one in use, the change is kept beside
it. `dd` in the list deletes one of your own palettes.

Renaming a habit on the settings screen renames it in your data too. Changing
`data_dir` does not move your files.

## Data

Your data is in `data_dir`, which is `~/ipoh-data` unless you change it. Habits
have one CSV file per month, such as `habits/2026-12.csv`, with one row for each
day you did a habit:

```csv
date,habit
2026-12-29,reading
2026-12-30,exercise
```

Money has one CSV file per month too, such as `money/2026-12.csv`. Spending is
negative:

```csv
date,amount,category,note
2026-12-30,-4.50,food,Coffee
```

Notes are Markdown files in `notes`, in folders if you like. `[[name]]` links to
a note by its name, and `[[folder/name]]` by its place.

Boards are folders in `boards`, one for each workspace with one for each board in it.
A card is a Markdown file there, such as `boards/work/website/fix-the-search.md`:

```markdown
---
column: doing
order: 2
---
# Fix the search

- [ ] Try it with long words
```

A smaller `order` is higher in the column. `board.md` next to the cards has the name
of the board and its columns, as in `- doing: In progress`, where cards use the first
part. `workspace.md` has the name of a workspace. A file without the lines on top is
a card in the first column.

Rent, salary and subscriptions that you add with `r` are in `money/recurring.csv`,
with one row for each. A day after the end of a month means its last day:

```csv
day,start,end,amount,category,note
1,2026-12-01,,-800.00,rent,Flat
```

Their entries, marked `↻`, appear on their day and are not written to the files of
the months, so two computers cannot add the same one twice. If you delete one for
a single month, or change it, `money/skipped.csv` remembers that. A change to the
whole series is for the entries to come, unless you give it an earlier date.

Savings goals are in `money/goals.csv`, and what you put aside is in
`money/savings.csv`:

```csv
date,goal,amount
2026-12-30,Japan trip,50.00
```

`reviews.csv` has the weeks that got a review.

You can edit these files by hand. If a row cannot be read, Ipoh tells you which
one and leaves the file alone.

## Sync

Ipoh syncs `data_dir` with a Git repository of its own. Make an empty **private**
one, since it will hold your notes and money. On the sync screen, press `e` to
enter its address and `s` to sync. Do the same on your other computers.

A sync commits your changes, puts them after the ones from the remote, and
pushes. It uses the `git` and SSH keys you already have, and never forces a push.
Entries added on two computers are all kept. If the same lines of a note changed
on both, the sync stops, names the file and leaves your files as they were. The
review of a week is different: both computers may start it, and a sync makes that one
note with the text from both.

Cards that were moved, added or changed on two computers are all kept. If the same
card moved on both, it goes where the computer that syncs last put it, and if one
deleted a card that the other changed, the card stays.

Your settings sync too, so a new computer gets your habits, budgets and colors with
the first sync. Changes to different settings on two computers are all kept. If both
changed the same one, the computer that syncs last keeps its own, and the sync
screen names it. Update Ipoh on all your computers, since older versions do not read
`settings.toml`.

An SSH key with a passphrase has to be in `ssh-agent`, since Ipoh cannot ask for
it. With `auto_sync = true` it also syncs when it opens and closes.

## License

[MIT](LICENSE), by stefx.
