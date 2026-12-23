---
name: depot-dock-labels
description: The depot's official dock label format. Use whenever a dock label has to be written, printed or checked for a parcel.
---
# Dock labels

One label per parcel, exactly four lines, no blank lines, a newline at the end of the file:

```
DOCK <slot>
PARCEL <parcel id in upper case>
WEIGHT <kilograms, rounded up to the next half: 2100 g is 2.5, 3000 g is 3.0>
CHECK <check mark>
```

The check mark is the sum of the digits of the parcel id, plus 7, times 3, modulo 97, always with two digits.
Files are named `<parcel id in lower case>.label`. Never invent a slot: it always comes from the yard.
