# HebergTonServ Desktop v0.4.40

## Stabilite et securite

- Desactivation des outils de developpement et des extensions WebView en production (#157).
- Ecritures atomiques serialisees et sauvegardes du stockage local (#158).
- Mise a jour des dependances Tauri, React Query, ESLint, TypeScript ESLint, Vitest, URL, zeroize et cookie (#159 a #169).

- Corrections des alertes Dependabot DOMPurify (3.5.0) et minimatch (11.0.7); le shim Monaco utilise la dependance corrigee.

## Outillage Bun

- Bun 1.4.5 epingle, CI Windows/Linux, cache isole et compilation autonome du Runner Manager (#172).
- Prototype sidecar stdio de diagnostic uniquement, non embarque en production.
- pnpm demeure le gestionnaire de paquets de production; migration definitive suivie dans #170 et #171.

## Distribution

- Le workflow Release valide les artefacts MSI/NSIS, signatures de mise a jour, latest.json et sommes SHA-256 avant publication.
- L'assistant IA experimental (#138) reste hors de cette version tant que le confinement des lectures natives n'est pas valide.
