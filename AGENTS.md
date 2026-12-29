# Athena: contract

Athena lasă un dispozitiv pe care omul l-a asociat să folosească ADB-ul unui telefon din orice rețea, ca și cum telefonul ar fi în cablu, și shell-ul unui calculator, așa cum îl dă `ssh`. Pe telefon le mai dă altor aplicații un serviciu privilegiat care cere permisiunea: API-ul lui și interfețele Shizuku și Stellar. Forma lungă: [`docs/`](docs/README.md).

**Stadiu: în dezvoltare, cu sursa publică și cu versiuni pre-release; niciuna nu este o versiune susținută.**

## Ce există

| Unde | Ce este | La ce nu are voie să ajungă |
|---|---|---|
| `crates/athena-api` | Contractul: protocoale, capabilități, coduri de închidere, cadre mărginite, cardul unui dispozitiv și propozițiile spuse unui om. Date și verificări | I/O, un runtime, alt crate Athena |
| `crates/athena-core` | Cine ce are voie: principali, permisiuni cu termen, evidența celor lăsați să intre. Ceasul i se dă | I/O |
| `crates/athena-net` | Cheia dispozitivului, endpoint-ul criptat, permisiunile păstrate, gazda, tunelul ADB, shell-ul, fișierele mici din folderul de stare (`store`) | O interfață |
| `crates/athena-adb` | ADB-ul telefonului, la care ajunge telefonul însuși: asocierea prin remedierea erorilor wireless și un client | Android: se testează pe un calculator |
| `crates/athena-app` | Singurul proprietar al cheii, al permisiunilor și al rețelei într-un proces. Cu `desktop`, și comanda `athena`, dispozitivele cunoscute și `Desk`-ul ferestrei | Xen |
| `crates/athena-view` | Cum arată desk-ul, permisiunile, rețeaua și extensiile, la fel pe calculator și pe telefon | Un sistem anume: ce diferă intră printr-un trait (`Place`, `Hands`) |
| `crates/athena-plugin-api` | Contractul cu o extensie: fișierul, manifestul, ce stă pe o pagină, ce se poate cere. Date și verificări. Ce este acolo o dată rămâne | I/O (în afară de alcătuirea unui fișier), un runtime, alt crate Athena decât `athena-api` |
| `crates/athena-plugin-runtime` | O pagină a unei extensii în interpretorul ei, prin două țevi | Orice al Athenei în afara acelui contract, orice fișier, orice rețea |
| `extensions/` | Extensiile Athenei și `sdk`, cu care se scrie una în Rust. Un workspace separat, pentru WebAssembly | Orice nu ar putea avea altă extensie |
| `crates/athena-ui` | Scenele, desenate cu Xen, pe calculator și pe telefon | Rețeaua, permisiunile |
| `crates/athena-desktop` | `athena-daemon`, serviciul care merge mai departe după ce se închide fereastra, și `athena-desktop`, fereastra care îl întreabă. Cu `--lend` arată terminalul în alte aplicații | O regulă despre cine ce are voie |
| `crates/athena-diag` | Ajutorul care scrie un minidump al unui program oprit de o eroare, pe Linux | Orice al Athenei |
| `crates/athena-android`, `android/` | Android: JNI, activitatea, brokerul, procesul privilegiat, biblioteca pentru alte aplicații (`android/api`), adaptoarele și clienții de probă pentru Shizuku și Stellar | O regulă despre cine ce are voie |
| `vendor/` | Biblioteci ale altora cu o schimbare de-a noastră, fiecare cu motivul în `PATCHES.md`, `vtcore` și copiile pe care `site-kit` le ține la fel (`axxa-*`) | |
| `experimental/athena-xen` | O fereastră care doar citește serviciul. Nu se livrează | |
| `site/`, `assets/`, `packaging/`, `fastlane/`, `xtask/`, `scripts/` | Site-ul, marca, intrarea din meniu, magazinul; verificarea, pachetele, instalarea | |

## Identitate

1. **Refuz implicit.** O permisiune înseamnă cine, ce și până când. Se verifică la sosire, la schimbarea tabelului și la expirare. Când se termină, închide conexiunea, cu tot ce s-a deschis prin ea.
2. **Gazda hotărăște, când este întrebată.** Un nume păstrat de dinainte, un dispozitiv ales sau o capabilitate spusă mai devreme nu sunt o permisiune. Cardul unui dispozitiv este afirmația lui: se arată lângă cheie și nu hotărăște nimic.
3. **O aplicație este utilizatorul, pachetul și certificatul ei.** Același pachet semnat de altcineva, sau în alt profil, nu moștenește nimic. Cine nu poate fi deosebit este refuzat.
4. **Contractul este portabil, partea privilegiată nu.** `athena-api` este tot ce trebuie să înțeleagă două părți, în orice limbaj. Ce face Android rămâne în partea de Android.
5. **Un singur proprietar într-un proces; interfețele întreabă.** Linia de comandă și fereastra merg pe același drum, prin aceeași bibliotecă.
6. **O singură viață.** Endpoint-ul se deschide și se închide după nevoie. Un serviciu foreground există cât timp este ceva în lucru. Există un singur watchdog, în procesul privilegiat.
7. **Clienții Shizuku și Stellar rulează așa cum sunt.** Numele, numerele tranzacțiilor și parcelele lor se păstrează întocmai.

## Reguli tari

- O schimbare a permisiunilor este pe disc înainte să fie în vigoare. Un fișier păstrat care nu este un tabel valid nu se înlocuiește niciodată.
- Un termen face curat; nu dă niciodată un drept. O operație privilegiată nouă cere un manager care trăiește acum.
- Din folderul de stare citește un serviciu și scrie oricare program al omului. Se scrie numai prin `athena_net::store`, din ce este pe disc și sub lacăt, iar cine a schimbat ceva pune serviciul să citească din nou (`athena_app::look`). Nimeni nu se uită la fișiere din timp în timp.
- Despre o comandă se notează cine și când, niciodată linia.
- Ce citește un om este o propoziție (`sentence!`, `t!`, în Java `Words.of`), scrisă acolo unde se spune. O eroare călătorește ca propoziție, nu ca text.
- Pozele călătoresc ca 64 × 64 de pixeli bruți. Niciun decodor nu citește octeți trimiși de alt dispozitiv.
- Pornirea telefonului nu activează nicio depanare și niciun build nu cere permisiunea pentru setările securizate. Numai serviciul privilegiat care rulează deja poate aduce înapoi depanarea wireless, în buildul de dezvoltare, cu acordul omului.
- O schimbare pe fir spune în [`docs/protocol.md`](docs/protocol.md) ce face cu ea un peer mai vechi.
- Niciun fișier nu vine din Stellar: licența lui este pe fiecare fișier. Ce se ia din Shizuku-Next își păstrează mențiunea.
- Cu ce se semnează o lansare stă la proprietar și în secretele GitHub. Numărul unui build doar crește, oricare ar fi canalul.

## Comenzi

| Ce | Comanda |
|---|---|
| Verificarea: format, Clippy, teste, testele din documentație, avertismente de securitate | `./check.sh`; una singură: `./check.sh test` |
| Codul de Android și testele lui în Java | `cargo xtask android-check`; are nevoie de JDK, SDK, NDK și `cargo-ndk` |
| Licențele și sursele a ce intră în program | `cargo deny --locked check` |
| Fereastra, cu dispozitive inventate | `cargo run -p athena-desktop -- --demo` |
| Programul întreg într-un desktop al lui, cu un al doilea calculator | `python3 -B scripts/places open mutter scripts/trial.py`; ce i se poate spune stă la începutul lui `scripts/trial.py` |
| Tunelul către un telefon adevărat | `scripts/phone-gate.sh`: numai telefonul de probă, pe care îl verifică singur |
| Pe calculatoarele și telefoanele proprietarului | `./dev.sh deploy <ținte>` compilează o dată și instalează; `--dry-run` doar se uită. Ce este proiectul stă în `dev.toml`, unde merg lucrurile, în lista privată a proprietarului |
| Pachete | `cargo xtask dist`, `cargo xtask android-release`, `cargo xtask android-play`; [`docs/release.md`](docs/release.md) spune ce cere fiecare |
| Propozițiile și traducerile lor | `cargo xtask languages`, după ce se schimbă un text; [`docs/languages.md`](docs/languages.md) spune cum se scrie una |
| Extensiile Athenei | `cargo xtask extensions` le compilează și le împachetează; testele: `cargo test --manifest-path extensions/Cargo.toml` |
| Site-ul | `bun scripts/build-site.js` îl construiește, `./dev.sh deploy site` îl publică |

## Capcane

- **Serviciul trăiește mai mult decât fereastra și decât buildul.** `athena-daemon` merge cu programul vechi până este înlocuit: întreabă-l pe cel care răspunde ce versiune este, ca `scripts/dev-ready.py`.
- **Fără `ATHENA_HOME=<folder gol>`, o probă este chiar omul.** Îi deschide cheia, dispozitivele și permisiunile. Pentru poze folosește `--demo`: fereastra obișnuită arată dispozitive adevărate.
- **Testele nu văd două programe deodată.** Setările, numele și identitatea schimbate din linia de comandă nu ajungeau la serviciul care rula, iar un dispozitiv uitat acolo revenea în listă; toate testele treceau (E-020). Ce fac împreună se încearcă cu `scripts/trial.py`.
- **Un telefon îngheață ce nu este pe ecran,** iar unii producători refuză și o pornire din fundal. Că o gazdă răspunde se vede numai cu ecranul stins, după minute (E-008, E-011).
- **O gazdă tăcută poate fi tot ocupată.** Biblioteca de rețea a refăcut handshake-ul cu fiecare releu iar și iar, de două ori din motive diferite (E-007, E-019). După o schimbare în `crates/athena-net` sau `vendor/iroh`, măsoară cât costă o gazdă în repaus, și fără internet.
- **Android refuză un pachet semnat cu altă cheie.** Un build de dezvoltare are cheia calculatorului care l-a făcut. Nu scoate niciodată aplicația ca să treci de asta: cheia, asocierile și permisiunile pleacă odată cu ea.
- **`languages/` vine din altă ramură.** Git urmărește aici numai modelul în engleză; o copie nouă a proiectului nu are traducerile.
- **`extensions/` este alt workspace.** `cargo fmt`, `cargo test` și `cargo common update` din rădăcină nu îl ating.
- **`/tmp` este în RAM, iar când se umple nu mai merge nimic pe calculator** (`ENOSPC`). Ce scrie o probă stă în `target/`, nu în `/tmp`. Cine a făcut un fișier, un emulator, un proces sau o ramură de probă le șterge în aceeași sesiune, pe orice mașină, și numai pe ale lui. La fel `.backup/` și copiile `main-<commit>` de pe GitHub: se șterg când schimbarea pe care o păzeau este în `main`.

<!-- common to all projects: changed in site-kit/agents/common.md, copied by kit.js -->
## În toate proiectele proprietarului

1. **Ce există este adevărul.** Unde fișierul acesta și codul spun altceva, codul are dreptate, iar fișierul se corectează în aceeași schimbare. Versiunile, datele, numerele și stările stau unde sunt ținute, nu aici.
2. **Numai la cuvântul proprietarului** se face commit, push, lansare, deploy sau publicare, ori se schimbă alt proiect. Fiecare se cere separat.
3. **Agnostic.** Nucleul nu numește niciun plugin, furnizor sau produs. Ce îi trebuie unuia este o capabilitate pe care o poate folosi oricare altul. Ce ar putea vrea altfel un om este o setare cu o valoare implicită, și fiecare setare are un efect.
4. **Nimic nu se simulează.** Ce s-a cerut pe nume se dă, sau se refuză cu motivul; nu se înlocuiește pe tăcute. Ce nu poate merge undeva spune asta acolo.
5. **În repaus nu rulează nimic.** Lucrul pornește de la un eveniment sau de la un singur termen, nu dintr-o întrebare repetată.
6. **Numai cifre măsurate,** cu locul în care au fost măsurate. Un buget se numește buget.
7. **Un secret rămâne unde este păstrat:** nu ajunge în jurnal, eroare, diagnostic, clipboard, argument sau test. Numele, adresa și mașina unui om real nu stau într-un depozit.
8. **Un program testat nu atinge ce este al omului:** fișiere, setări, chei, desktopul, programul care îi rulează. Are foldere de unică folosință în `target/` și un desktop izolat (`scripts/places`); pe telefon (NX) este alt pachet, în profilul de lucru al agenților, pe un ecran virtual, cu al lui stins. Herdr, în care rulează toți agenții, nu se oprește, nu se mută, nu se înlocuiește, iar socketurile lui nu se ating.
9. **Făcut o singură dată.** Ce îi trebuie unei interfețe se face în Xen, pentru toți: scrie ce vrea să facă un om, sau un test care pică, în `~/Projects/Xen/docs/todo/`. Nu se repară și nu se ocolește în altă parte. Pachetele Xen au toate aceeași versiune exactă și se mută împreună, după notele din `docs/user/migrations/` de acolo. Codul și scripturile comune se schimbă în `~/Projects/site-kit`; proiectele au copii.
10. **O singură versiune a unei biblioteci.** Dependențele se declară o dată, în `Cargo.toml` din rădăcină. `cargo common` oprește un build cu o versiune mai veche decât a altui proiect; `cargo common update` o aduce pe cea nouă. Verificarea nu se oprește.
11. **`unsafe`** stă numai în crate-uri mici, fiecare pentru o platformă, cu motivul la fiecare bloc.
12. **Scris în aceeași zi:** o regulă care leagă mai mult de un fișier, în `docs/decisions/NNNN-nume.md` (o schimbare împotriva uneia începe prin a o schimba pe ea, și numai proprietarul face una `Accepted`); ce s-a întâmplat, și ce n-a mers, în jurnal, ca `E-NNN`. `VERIFIED` înseamnă văzut prin intrarea reală. Un pas pe care îl vede un om îl închide proprietarul.
13. **Limba.** Codul și documentele sunt în engleză, fișierul acesta în română. `docs/todo/` și `docs/user/` pot fi în română.
<!-- /common -->
