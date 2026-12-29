# Google Play la fiecare release

Înainte de fiecare trimitere, cu `gpc` (numai citire), comparat cu aplicația de acum:

- iconița, imaginea mare și capturile: `gpc images list -p ro.athena --locale en-US --type icon|featureGraphic|phoneScreenshots`;
- textele: `gpc listings get -p ro.athena --locale en-US`;
- versiunile de pe canale: `gpc tracks list -p ro.athena`.

Capturile se refac cu `ATHENA_STORE_SHOTS=<dosar> cargo test -p athena-ui store_screenshots -- --ignored`.

- [x] dev.7: capturi noi, făcute pe Xen dev.10.
- [ ] Testul închis: cel puțin 12 testeri rămași 14 zile, apoi cererea de acces la producție. Testarea deschisă se poate abia după ea.
- [ ] Când aplicația este publică: pagina ei din Google Play ia locul grupului și al testului pe `/install` (`TODO` în `site/site.js`) și în README.
