# Rapport des travaux sur la génération de colonnes

**Périmètre :** diagnostic, fiabilisation et accélération du solveur Rust de
p-médian capacitaire. Ce rapport retrace les hypothèses, les essais, les
régressions observées et les changements retenus jusqu’au 14 décembre 2026.

## 1. Problème de départ

Le solveur pouvait afficher un objectif apparemment correct tout en continuant
à trouver des colonnes de coût réduit négatif. La question importante était de
distinguer trois situations :

- le maître restreint a-t-il atteint le même objectif que le maître complet ?
- le pricing exact a-t-il réellement prouvé qu’il ne reste aucune colonne
  admissible de coût réduit négatif ?
- le temps est-il passé dans le pricing ou dans la reconstruction et la
  résolution répétées du maître restreint (RMP) ?

Ces notions ne sont pas interchangeables. L’égalité entre l’objectif du RMP et
une borne inférieure valide, telle que la relaxation compacte, certifie
l’objectif LP. Elle ne prouve pas que le pricing a épuisé toutes les colonnes
négatives. La certification stricte de génération de colonnes reste le calcul
exact du coût réduit minimal.

## 2. Chronologie du diagnostic et des essais

### Certification et comparaison des solveurs de pricing

Les tests sur petites instances ont confirmé que le pricing par programmation
dynamique et le pricing MILP HiGHS donnent les mêmes coûts réduits sur les
cas comparés, notamment `pmed1` après 20 itérations. Cela a écarté une
discordance évidente entre ces deux solveurs comme explication générale des
coûts réduits négatifs.

Des tests de certification finale ont également été ajoutés : ils vérifient
que le pricing exact ne trouve plus de coût réduit inférieur à la tolérance,
que les variables artificielles sont nulles et que les colonnes en base ont
un coût réduit nul. La solution finale recalcule le pricing avec les duales
exactes du RMP final.

L’archive de logs fournie par l’utilisateur constitue le témoin de référence
historique : l’ancienne version atteignait la convergence stricte sur
`pmed1` à l’itération 987, avec un objectif de 5819, un coût réduit final
proche de zéro, 12 299 colonnes et environ 412 secondes. Une version modifiée
avec lissage dual fixé à 0,5 avait régressé; le lissage a donc été désactivé
par défaut (`dual_smoothing = 1.0`). Il est resté facultatif.

La demande d’arrondir systématiquement les valeurs a aussi été examinée.
Aucun test n’a montré que l’arrondi était la cause du défaut. Aucun arrondi
général n’a été ajouté : il pourrait changer le problème continu au lieu de
corriger le mécanisme de certification.

### Mesure du coût RMP et reprise de HiGHS

Le profilage de l’implémentation qui reconstruisait le maître à chaque tour
sur `pmed1`, pendant 100 itérations, a donné :

| Mesure | Temps |
|---|---:|
| Temps total | 13,845 s |
| Construction/résolution RMP | 13,771 s |
| Pricing | 0,052 s |

Le RMP représentait donc environ 99,5 % du temps mesuré. Les résultats après
100 tours étaient un objectif de 5969,393, un coût réduit minimal de
-173,189 et 7 494 colonnes. La piste prioritaire est devenue la réutilisation
du maître, plutôt qu’une optimisation prématurée du pricing.

Le wrapper Rust `good_lp` ne fournissait pas de chemin sûr évident pour
réoptimiser le même modèle résolu après l’ajout de colonnes. Le RMP a donc été
remplacé par un modèle HiGHS persistant : les nouvelles colonnes sont ajoutées
au modèle existant via `highs-sys`, puis HiGHS est relancé avec le simplexe et
le presolve désactivé afin de préserver le bénéfice de la base précédente.
Cette voie utilise du FFI `unsafe`; les tests de faisabilité, d’objectif et
de pricing sont donc essentiels.

Un premier test de convergence a échoué parce qu’il utilisait le mode
mono-colonne, alors que le cas de référence était multi-colonne. En mono, le
solveur avait atteint sa limite de 1 000 itérations avec un objectif de
6341,948 et un coût réduit final de -384,115; ce n’était pas un défaut du
pricing incrémental. En mode multi-colonne, l’objectif 5819 et la convergence
exacte ont été rétablis.

### Mono-colonne, multi-colonne et lots limités

La croissance de `|K|` s’explique par la définition du mode multi-colonne :
il peut ajouter une colonne négative par site à chaque itération, et pas une
seule colonne globale. Le mode mono-colonne allège le maître, mais peut
progresser beaucoup moins vite.

L’option `--batch-size N` a été ajoutée pour sélectionner les `N` meilleures
colonnes négatives calculées avec le pricing exact. Les comparaisons complètes
sur `pmed1` donnent :

| Stratégie | Itérations | Colonnes finales | Temps mesuré | Certificat |
|---|---:|---:|---:|---|
| Mono-colonne | 1 000 (limite) | 1 300 | 10,64 s | Pas convergé; coût réduit -384,115 |
| Multi-colonne sans limite | 222 | 8 464 | 10,87 s | Convergence exacte |
| Lot de 5 | 671 | 3 632 | 13,39 s | Convergence exacte |
| Lot de 10 | 411 | 4 179 | 10,99 s | Convergence exacte |

Le lot de 10 réduit presque de moitié la taille du pool par rapport au mode
multi-colonne sans limite, à temps total comparable. Le lot de 5 réduit
davantage le pool, mais prend plus de temps. Aucun changement de comportement
par défaut n’a été fait. Le choix reste accessible par la CLI.

À 20 itérations, les lots 5 et 10 respectaient bien leur plafond et
conservaient des coûts réduits exacts négatifs, comme attendu avant la
convergence. Les mesures d’objectifs et de pools sur un nombre fixe
d’itérations variaient selon les duales et les colonnes générées; la
comparaison finale s’est donc appuyée sur la convergence complète et son
certificat.

### Pool initial dérivé d’une affectation

Une initialisation complémentaire a été expérimentée : choisir heuristiquement
`p` sites et créer des colonnes correspondant à une affectation admissible,
puis ajouter ces colonnes au pool existant. Sur `pmed1`, la solution restait
exacte mais la convergence régressait :

| Pool initial | Itérations | Colonnes finales | Temps |
|---|---:|---:|---:|
| Existant | 222 | 8 464 | 10,9 s |
| Augmenté par le seed d’affectation | 286 | 11 873 | 17,4 s |

Le démarrage avec le seul seed n’a pas terminé en 180 secondes; l’essai a été
interrompu. L’heuristique n’a pas été conservée et n’altère pas le pool par
défaut.

### Lissage des duales

Le lissage sert uniquement à guider la génération de colonnes; le test
d’arrêt continue d’utiliser le pricing exact sur les duales exactes. Avec le
RMP HiGHS incrémental, les mesures complètes sur `pmed1` ont donné :

| Poids courant `W` | Itérations | Colonnes | Temps |
|---:|---:|---:|---:|
| 1,0 (pas de lissage) | 222 | 8 464 | 10,87 s |
| 0,75 | 176 | 6 399 | 8,86 s |
| 0,5 | 157 | 5 899 | 5,68 s |

Les trois configurations testées ont atteint l’objectif 5819 avec un coût
réduit final proche de zéro. Un essai à 100 itérations montrait déjà une
meilleure progression et moins de colonnes avec les poids plus lissés.

Ces résultats diffèrent de l’essai antérieur où le poids 0,5 ralentissait la
convergence : le backend RMP et son comportement de base ont changé entre les
deux campagnes. Pour éviter de réintroduire une régression silencieuse, le
lissage n’est toujours pas activé par défaut. Il est maintenant optionnel via
`--dual-smoothing W`, en particulier avec `--multi-column`. Aucun algorithme
proximal ou box-step adaptatif supplémentaire n’a été ajouté : les mesures
favorisent ici le lissage fixe déjà disponible, et ne justifient pas une
nouvelle règle adaptative.

### Comparaison des deux modes de certification

Une comparaison distincte, sur la même instance et en mode multi-colonne, a
mesuré :

| Mode | Itérations | Objectif | Coût réduit final | Colonnes | Temps |
|---|---:|---:|---:|---:|---:|
| Pricing exact jusqu’à convergence | 222 | 5819 | environ 0 | 8 464 | 9,35 s |
| Égalité avec la borne compacte | 182 | 5819 | -22,945 | 8 206 | 8,28 s |

La résolution compacte a pris environ 0,12 s, soit environ 8,40 s au total
pour ce mode. Il certifie le même objectif LP plus tôt, mais le coût réduit
négatif montre explicitement que le pricing n’a pas épuisé toutes les
colonnes. `--compact` ne doit donc pas être interprété comme un certificat de
convergence du pricing.

## 3. Modifications conservées

- Réutilisation du modèle RMP HiGHS et ajout incrémental des colonnes, avec
  récupération des duales et des variables primales.
- Certification stricte par coûts réduits conservée; certification de
  l’objectif par borne compacte rapportée séparément.
- `--batch-size N`, `--multi-column` et `--dual-smoothing W` permettent de
  comparer les stratégies sans changer les réglages par défaut.
- Le profil de compilation `[profile.dev] opt-level = 3` accélère
  l’exécution lancée avec `cargo run`, mais ne transforme pas le profil Cargo
  `dev` en profil `release`.
- Aucun arrondi systématique des coûts ou demandes n’a été ajouté.

Exemples :

```sh
cargo run -- data/orlib/pmed1.txt
cargo run -- --multi-column --batch-size 10 data/orlib/pmed1.txt
cargo run -- --multi-column --dual-smoothing 0.5 data/orlib/pmed1.txt
cargo run -- --compact data/orlib/pmed1.txt
```

Le CLI utilise un plafond élevé d’itérations (1 000 000); atteindre 500
itérations ne suffit donc pas à provoquer l’arrêt. Sans `--compact`, le
solveur continue jusqu’au certificat exact ou au plafond. `--compact` peut
arrêter plus tôt sur l’égalité des bornes, sans certifier le pricing.

## 4. Validation et traçabilité Git

À la dernière validation, `cargo test --quiet` passe avec 17 tests;
`cargo fmt --check` et `git diff --check` passent également. Les tests
couvrent notamment l’accord DP/MILP, la limite de colonnes par lot, la
convergence exacte sur `pmed1`, le lissage facultatif et la distinction entre
les deux certificats.

Les commits de la série sont :

| Commit | Objet |
|---|---|
| `74d4343` | Point de retour Git initial |
| `2e2235a` | Préserver la certification exacte |
| `a3b7f24` | Mesurer RMP et pricing |
| `ba7752c` | Réutiliser le maître HiGHS |
| `a6a20a1` | Ajouter les lots bornés |
| `6e222f6` | Documenter l’essai du pool initial |
| `eb9fec7` | Exposer le lissage dual facultatif |
| `5524ba9` | Documenter la comparaison des certificats |

Les branches de travail correspondent aux sujets : `todo/reuse-highs-master`,
`todo/limit-column-batches`, `todo/strengthen-initial-columns`,
`todo/evaluate-dual-stabilization` et `todo/benchmark-certificate-modes`.
Les dix TODO créés pendant le travail sont marqués terminés.

Les rapports et journaux sous `visualizations/` n’ont pas été inclus dans ces
commits. Des rapports apparaissaient modifiés ou non suivis et plusieurs logs
étaient présents dans le worktree; ces artefacts ont été laissés séparément
des changements de code.
