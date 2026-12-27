# Translations of Inno Setup

`ChineseTraditional.isl` and `ChineseSimplified.isl` are the texts of Inno Setup
itself (buttons, wizard pages). Inno Setup does not install them, because they are
unofficial translations.

They are copies from
[`Files/Languages/Unofficial`](https://github.com/jrsoftware/issrc/tree/is-6_7_4/Files/Languages/Unofficial)
in the Inno Setup repository, tag `is-6_7_4`, with one change: they call the user
你, as Floret does everywhere, where the originals say 您. Whoever updates them
replaces that again (`sed -i 's/您/你/g'`). Their translators are named at the
top of each file, and the
[license of Inno Setup](https://github.com/jrsoftware/issrc/blob/is-6_7_4/license.txt)
applies.

Floret's own texts are in [`../floret.iss`](../floret.iss).
