/* More fictional projects for the README images, in the format of ui/format.js. driftmap and quietfeed come from ui/test/data.js. */
window.MEMORIE_USER = '';
window.MEMORIE = window.MEMORIE.filter(p => p.id === 'driftmap' || p.id === 'quietfeed').map(p => ({...p, cut: undefined, saved: undefined}));
window.MEMORIE.splice(1, 0,
{ id: 'house', root: 'Documents/House renovation', used: {minutes: 95, by: 'claude'}, kind: 'folder', name: 'House renovation', raw: `
Budget.xlsx|58|184 KB|44|Y|95|Added the second plumbing quote|Quotes compared.xlsx Plumbing quote B.pdf
Schedule.xlsx|24|153 KB|27|C|95|Moved the tiling one week later|Budget.xlsx
Contacts.md|5|3.7 KB|12|Y|4200|Added the electrician|
Plans/Ground floor.pdf|26|960 KB|11|Y|2900|Replaced with the version that has the wider door|Measurements.xlsx
Plans/First floor.pdf|14|2.3 MB|7|Y|8800|Marked the wall that comes down|Measurements.xlsx
Plans/Measurements.xlsx|19|202 KB|18|C|2900|Corrected the hall width|
Plans/Wiring.pdf|9|836 KB|5|Y|6100|Added two sockets beside the stairs|Ground floor.pdf
Plans/Old survey.pdf|3|7.6 MB|1|Y|52000|Scanned from paper|
Quotes/Quotes compared.xlsx|28|182 KB|19|C|95|Compares both plumbers line by line|Plumbing quote A.pdf Plumbing quote B.pdf Kitchen quote.pdf
Quotes/Plumbing quote A.pdf|7|527 KB|2|Y|7100|Added the signed copy|
Quotes/Plumbing quote B.pdf|8|1.7 MB|2|Y|95|Added the revised copy|
Quotes/Kitchen quote.pdf|11|1.5 MB|4|Y|3300|Now includes the worktop|Worktops.md
Quotes/Windows quote.pdf|6|407 KB|2|Y|10300|Added to the folder|
Quotes/Electrical quote.pdf|5|225 KB|2|Y|6100|Added two extra sockets|Wiring.pdf
Kitchen/Worktops.md|13|12 KB|9|Y|3300|Chose the oak worktop|worktop-oak.jpg
Kitchen/Appliances.xlsx|10|97 KB|13|C|5000|Added the size of each appliance|Kitchen layout.png
Kitchen/Kitchen layout.png|17|1.7 MB|8|Y|5000|Moved the oven beside the window|Ground floor.pdf
Kitchen/worktop-oak.jpg|2|3.4 MB|1|Y|3300|Added as a reference|
Kitchen/worktop-stone.jpg|2|3.7 MB|1|Y|9000|Added as a reference|Worktops.md
Bathroom/Tiles.md|12|5.1 KB|10|Y|1500|Switched to the smaller tile|tile-sample.jpg
Bathroom/tile-sample.jpg|2|3.7 MB|1|Y|1500|Photo of the new sample|
Bathroom/Shower.md|7|6.3 KB|6|C|7100|Compared three trays|
Bathroom/Drain position.png|4|499 KB|3|Y|7100|Marked from the site visit|Plumbing quote A.pdf
Permits/Application.docx|15|106 KB|14|C|11800|Answered the question about the facade|Letter from council.pdf First floor.pdf
Permits/Letter from council.pdf|6|410 KB|1|Y|13000|Added the reply|
Permits/Neighbour notice.docx|4|55 KB|3|C|14500|Shortened to one page|
Site photos/hall-before.jpg|3|3.0 MB|1|Y|30000|Added before the work|
Site photos/hall-week-2.jpg|3|3.2 MB|1|Y|9900|Shows the open ceiling|
Site photos/kitchen-before.jpg|2|3.0 MB|1|Y|30000|Added before the work|
Site photos/kitchen-week-4.jpg|3|3.9 MB|1|Y|2100|Shows the new pipes|Kitchen layout.png
Site photos/roof.jpg|2|2.1 MB|1|Y|26000|Added after the storm|
Site photos/stairs.jpg|1|1.4 MB|1|Y|9900|Added for the carpenter|
Notes/Site visit March.md|8|2.6 KB|5|Y|30000|Added the damp corner|hall-before.jpg
Notes/Site visit May.md|11|9.1 KB|6|Y|2100|Listed what is still open|kitchen-week-4.jpg Schedule.xlsx
Notes/Questions for builder.md|6|9.8 KB|15|Y|2100|Two questions answered|
!Decision|80|16|Y|95|Stay under the total budget|Kept after the second quote|Budget.xlsx Quotes compared.xlsx Schedule.xlsx
!Decision|44|9|Y|2900|Open the kitchen to the hall|Widened the door on the plan|Ground floor.pdf Kitchen layout.png Application.docx
!Decision|20|5|Y|3300|Oak worktop, not stone|Confirmed with the kitchen quote|Worktops.md Kitchen quote.pdf
!Fact|25|4|C|11800|The facade cannot change|Taken from the council letter|Letter from council.pdf Application.docx Windows quote.pdf
!Fact|10|3|Y|30000|Damp north corner|Seen again in May|Site visit March.md First floor.pdf
!Task|17|4|C|95|Choose a plumber|Both quotes are ready|Quotes compared.xlsx Plumbing quote A.pdf Plumbing quote B.pdf
!Task|7|2|Y|1500|Order the bathroom tiles|Waiting for the final area|Tiles.md Measurements.xlsx
~|12|6|C|95|Compare the plumbers|Plumber B costs less overall|Quotes compared.xlsx Budget.xlsx
~|9|5|C|11800|Reply to the council|Answered the facade question|Application.docx Letter from council.pdf
~|6|3|X|5000|Will the oven fit?|Yes, with four centimetres to spare|Appliances.xlsx Kitchen layout.png Measurements.xlsx`},

{ id: 'tallybook', root: 'Work/tallybook', used: {minutes: 1700, by: 'claude'}, kind: 'repo', name: 'tallybook', raw: `
README.md|7|2.1 KB|8|Y|1900|Added an example import|
CLAUDE.md|9|9.6 KB|10|Y|2600|Asked for tests with every import rule|
Cargo.toml|2|774 B|9|X|1700|Removed an unused library|
cli/main.rs|14|4.6 KB|18|C|1700|Prints totals in aligned columns|args.rs ledger.rs
cli/args.rs|6|5.8 KB|11|C|4000|Accepts a date range||1 Unused variable range_end
cli/table.rs|8|8.6 KB|9|X|1700|Aligns decimal points|main.rs
cli/colors.rs|2|7.8 KB|3|X|9000|Turned off when output is saved|table.rs
core/ledger.rs|48|20 KB|39|C|1700|Rejects entries that do not add up|entry.rs account.rs money.rs
core/entry.rs|16|11 KB|20|C|3500|Keeps the original line of text|
core/account.rs|12|4.1 KB|14|X|5000|Allows accounts inside accounts|
core/money.rs|22|19 KB|16|X|2600|Counts in cents, never in fractions|
core/report.rs|18|6.5 KB|22|C|1700|Groups by month|ledger.rs table.rs
import/csv.rs|20|7.8 KB|25|C|1900|Detects the separator|entry.rs rules.rs
import/rules.rs|13|3.6 KB|17|Y|1900|Added a rule for refunds|
import/ofx.rs|7|3.2 KB|6|X|11000|Reads old bank files|entry.rs|2 Unclosed date field in old files
import/samples/card.csv|1|14 KB|2|Y|1900|Added a refund|csv.rs
import/samples/bank.csv|1|22 KB|2|Y|8000|Added a transfer|csv.rs
import/samples/old.ofx|1|15 KB|1|X|11000|Added as an example|ofx.rs
tests/ledger_test.rs|6|15 KB|12|C|1700|Covers entries that do not add up|ledger.rs
tests/money_test.rs|5|3.1 KB|8|X|2600|Covers rounding|money.rs
!Decision|90|11|Y|2600|Money is always whole cents|Applied to imports|money.rs ledger.rs csv.rs
!Decision|40|7|Y|3500|The text file is the truth|Kept the original line|entry.rs ledger.rs README.md
!Fact|12|3|C|1900|Banks disagree on date order|Found in two samples|csv.rs card.csv
!Task|15|3|X|1700|Yearly report|Monthly groups are ready|report.rs
~|10|6|C|1700|A cent goes missing|Rounding happened twice|money.rs ledger.rs
~|6|4|C|1900|Import card statements|Refunds are read correctly|csv.rs rules.rs`},

{ id: 'orchard', root: 'Work/orchard-sensors', used: {minutes: 5800, by: 'claude'}, kind: 'repo', name: 'orchard-sensors', raw: `
README.md|6|6.9 KB|7|Y|6300|Added a wiring photo|
CLAUDE.md|8|3.2 KB|9|Y|5900|Added how to flash a test board|
firmware/main.c|62|18 KB|48|C|5900|Sleeps between readings|radio.c probe.c power.c
firmware/radio.c|26|27 KB|31|C|5900|Sends only when values change|packet.h|3 packet_size is not declared
firmware/probe.c|12|11 KB|19|X|7700|Averages five readings|
firmware/power.c|19|10 KB|23|C|5900|Turns the probe off after use|
firmware/packet.h|4|1.2 KB|8|X|10100|Added the battery level|
firmware/board.h|2|1.6 KB|5|Y|14000|Matched the second board|main.c
gateway/receive.py|15|5.6 KB|17|X|6300|Drops repeated packets|decode.py
gateway/decode.py|8|7 KB|11|X|10100|Reads the battery level|packet.h|1 Battery level test fails
gateway/save.py|6|8.2 KB|9|C|6300|Writes one file each day|receive.py
data/north.csv|4|2.3 MB|60|X|5800|New readings from this morning|save.py
data/south.csv|4|2.1 MB|60|X|5800|New readings from this morning|save.py
data/slope.csv|3|1.7 MB|52|X|5800|New readings from this morning|save.py
!Decision|52|9|Y|5900|One battery lasts a season|Measured at seven months|power.c main.c radio.c
!Fact|21|4|C|7700|Wet soil slows the signal|Seen after rain|radio.c north.csv
!Task|11|2|Y|5800|Warn before the first frost|Needs one more week of data|receive.py slope.csv
~|13|8|C|5900|Batteries die in a month|The probe stayed on|power.c probe.c main.c`},

{ id: 'fieldguide', root: 'Documents/Field guide', used: {minutes: 8900, by: 'claude'}, kind: 'folder', name: 'Field guide', raw: `
Outline.md|42|4.4 KB|33|Y|8900|Merged the two coastal chapters|Coast.md Wetland.md Woodland.md Hills.md City.md
Chapters/Coast.md|24|6.5 KB|21|C|8900|Joined with the harbour text|gulls.png
Chapters/Wetland.md|18|7.6 KB|16|Y|10400|Rewrote the opening|heron.png
Chapters/Woodland.md|30|15 KB|25|C|9600|Added the winter section|owl.png
Chapters/Hills.md|13|5.1 KB|11|Y|15800|Shortened by a page|kite.png
Chapters/City.md|9|8.4 KB|7|X|20100|First full draft|
Drawings/gulls.png|5|1.0 MB|4|Y|12000|Cleaner outline|
Drawings/heron.png|6|2.0 MB|3|Y|13300|Added the flight shape|
Drawings/owl.png|8|1.1 MB|5|Y|9600|Added the winter coat|
Drawings/kite.png|3|868 KB|2|Y|21000|Added the tail shape|
Drawings/swift.png|2|1.1 MB|1|Y|22000|Added a first sketch|City.md
Sources/Sightings.xlsx|22|199 KB|29|C|9600|Removed repeated entries|Woodland.md Wetland.md
Sources/Names.xlsx|11|40 KB|12|X|14400|Checked the Latin names|Coast.md Hills.md
Sources/Calls.md|6|7.6 KB|8|C|16000|Described six calls|
!Decision|66|8|Y|8900|Arrange birds by place|Applied to the coast chapters|Outline.md Coast.md Woodland.md
!Decision|28|5|Y|13300|Draw every bird in flight|Added to the heron|heron.png gulls.png kite.png
!Fact|8|2|C|9600|Owls move lower in winter|Confirmed in the sightings|Sightings.xlsx owl.png
~|10|5|C|8900|Two chapters overlap|Joined into one|Coast.md Outline.md
~|5|3|X|14400|Check the names|Three were out of date|Names.xlsx`});
