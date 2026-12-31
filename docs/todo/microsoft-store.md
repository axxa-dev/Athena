# Microsoft Store

`Athena: Remote Shell & ADB`, ID `9NSB5CZKDWHK`, https://apps.microsoft.com/detail/9NSB5CZKDWHK. Numele este cel din Google Play. Prima
trimitere: 31 decembrie 2026, pachetul 0.1.16.0. Până apare, Windows primește arhiva din release, iar pagina `/install` spune asta.

- [x] Numele rezervat; identitatea stă în variabilele `MSIX_IDENTITY`, `MSIX_PUBLISHER`, `MSIX_PUBLISHER_DISPLAY` din GitHub.
- [x] `packaging/windows`: manifestul, pozele, `pack-msix.ps1`; aliasul `athena.exe` pentru terminal.
- [x] Pachetul din `windows.yml`, instalat și pornit acolo pe un Windows Server, cu un certificat de o singură folosință.
- [x] O Athena din Store spune că Store-ul o actualizează și că nu poate porni odată cu sesiunea.
- [x] Textele și capturile: `packaging/windows/store`. Capturile sunt din programul adevărat, cu calculatoare inventate (`scripts/trial.py`).
- [ ] Certificarea, apoi Store-ul întâi pe `/install` (`TODO` în `site/site.js`) și în README.
- [ ] Încercată pe un Windows al cuiva: fereastra, asocierea, terminalul, comenzile date de alt dispozitiv.
- [ ] Pornirea odată cu sesiunea dintr-un pachet: `windows.startupTask`.

## O versiune nouă

`gh workflow run windows.yml --ref main -f release=dev.N` face artefactul `windows-msix` (nesemnat: Store-ul îl semnează). N este mai mare
decât cel dinainte. În Partner Center: o trimitere nouă, pagina Packages, apoi „What's new”.
