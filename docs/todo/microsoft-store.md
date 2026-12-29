# Microsoft Store: încă nu

Athena nu este în Microsoft Store. Până atunci, Windows primește arhiva din release, iar pagina `/install` spune asta.
Model: `packaging/windows` și jobul `msix` din Peersus.

- [ ] Numele rezervat în Partner Center (contul proprietarului): dă identitatea și editorul pachetului.
- [ ] `packaging/windows`: `AppxManifest.xml`, pozele, `pack-msix.ps1`; aliasul `athena.exe` pentru terminal.
- [ ] Pachetul MSIX în `windows.yml`, ca artefact, apoi în release.
- [ ] Programele încercate pe un Windows adevărat: fereastra, serviciul, asocierea, comenzile date de alt dispozitiv.
- [ ] Un program din Store nu se înlocuiește singur: actualizarea din Athena trebuie să spună asta, ca la Flatpak.
- [ ] Textele, capturile, politica de confidențialitate și vârsta, apoi trimiterea.
- [ ] La sfârșit: Store-ul întâi pe `/install` (`TODO` în `site/site.js`) și în README.
