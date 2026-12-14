#set page(paper: "a4", margin: 22mm)
#set text(size: 10pt)
#set par(justify: true, leading: 0.65em)

= Résolution du problème de localisation

Ce document décrit l’implémentation présente dans ce projet : les données
chargées, les modèles effectivement résolus, les échanges entre le problème
maître et le pricing, ainsi que les résultats produits. Il ne détaille pas la
théorie générale de la génération de colonnes.

== Problème traité

L’instance contient un ensemble de clients $I$, un ensemble de sites candidats
$J$, un nombre exact $p$ de sites à ouvrir, les demandes $w_i$, les capacités
$C_j$, les coûts fixes $f_j$ et les coûts unitaires $d_(i,j)$. Le coût d’affecter
le client $i$ au site $j$ est $w_i d_(i,j)$.

La formulation compacte utilise des variables d’ouverture $y_j$ et
d’affectation $x_(i,j)$, toutes deux continues entre 0 et 1 :

$ min sum_(j in J) f_j y_j + sum_(i in I) sum_(j in J) w_i d_(i,j) x_(i,j) $

avec une affectation complète de chaque client, exactement $p$ unités
d’ouverture, le lien $x_(i,j) <= y_j$ et les contraintes de capacité
$sum_i w_i x_(i,j) <= C_j y_j$. Cette formulation est résolue comme un
programme linéaire par HiGHS. Le maître restreint est lui aussi continu :
aucune résolution entière finale n’est lancée.

== Chargement et validation des instances

Les données sont normalisées dans `Instance` (`src/instance.rs`) :

- `from_general_format` lit `n_clients n_sites p`, puis une capacité et un coût
  fixe par site, puis la demande et les coûts vers chaque site pour chaque
  client.
- `from_lorena_senne` lit des coordonnées, capacités et demandes. Il suppose
  que clients et sites sont les mêmes points, que les coûts fixes sont nuls,
  et calcule les distances euclidiennes arrondies vers le bas.
- `from_orlib_pmedian` lit le format graphe de Brunel/OR-Library, calcule les
  plus courts chemins par Floyd–Warshall, puis représente le problème
  non capacitaire avec demande unitaire, capacité $n$ à chaque site et coûts
  fixes nuls.

`Instance::validate` vérifie les dimensions, $1 <= p <= |J|$ et que la demande
totale ne dépasse pas la somme des $p$ plus grandes capacités. Les distances
OR-Library sont symétriques; en cas d’arête répétée, la dernière valeur lue est
utilisée, conformément aux indications du jeu de données.

Les fichiers `data/orlib/pmed1.txt` à `pmed3.txt` proviennent de
#link("https://people.brunel.ac.uk/~mastjjb/jeb/orlib/pmedinfo.html")[OR-Library].

== Colonnes et problème maître

Une colonne `Cluster` (`src/cluster.rs`) est un couple formé d’un site $j$ et
d’un sous-ensemble de clients admissible pour sa capacité. Sa valeur est
$f_j + sum_(i in S) w_i d_(i,j)$. Les indices des clients sont triés et
dédoublonnés lors de sa création.

Le réservoir initial (`generate_initial_clusters`, `src/colgen.rs`) est
construit ainsi :

1. pour chaque site, les clients sont parcourus par distance croissante et
   ajoutés gloutonnement tant que la capacité le permet ;
2. pour chaque client, des colonnes singleton sont ajoutées vers ses deux
   sites les plus proches, si elles sont admissibles ;
3. les colonnes identiques sont éliminées.

Dans `RestrictedMasterProblem` (`src/rmp.rs`), chaque colonne reçoit une
Les variables de décision du maître ne sont donc pas les $x_(i,j)$ de la
formulation compacte : chaque colonne $k$ représente un cluster
$(j_k, S_k)$, c’est-à-dire un site et un sous-ensemble admissible de clients,
et reçoit une variable continue $z_k >= 0$. Pour une solution entière, les
clusters sélectionnés couvrent chaque client exactement une fois : leurs
ensembles de clients forment une partition de $I$, sur $p$ sites distincts.

Ici, le maître est résolu en relaxation linéaire et les $z_k$ peuvent être
fractionnaires. Il impose la couverture exacte pondérée de chaque client, un
total de $p$ unités de clusters et au plus une unité par site. La solution
fractionnaire n’est donc pas nécessairement une partition littérale : un
client peut être réparti entre plusieurs clusters via leurs poids $z_k$. Les
variables artificielles de couverture et de cardinalité rendent le premier
maître résoluble; elles coûtent `BIG_M = 10^7`. Après la génération, leur somme
doit être inférieure à $10^(-6)$, sinon la résolution retourne une erreur.

Les valeurs $x_(i,j)$ et $y_j$ ne sont pas des variables du maître de
génération de colonnes; elles se déduisent de ses variables $z_k$. Le niveau
d’ouverture d’un site est $y_j = sum_(k: "site"(k)=j) z_k$ et l’affectation
fractionnaire d’un client à un site est
$x_(i,j) = sum_(k: i in S_k, "site"(k)=j) z_k$.

== Pricing et cycle d’exécution

À chaque itération, `solve_column_generation` (`src/colgen.rs`) :

1. résout le maître restreint en LP et extrait les duales $alpha_i$, $beta$ et
   $gamma_j$ ;
2. résout un sous-problème de pricing pour chaque site ;
3. ajoute les colonnes de coût réduit négatif qui ne sont pas déjà présentes ;
4. répète jusqu’au critère d’arrêt ou à la limite d’itérations ;
5. résout une dernière fois le maître continu et renvoie ses valeurs.

Pour un site $j$, le pricing sélectionne un sous-ensemble admissible en
minimisant

$ f_j - beta - gamma_j + sum_(i in S) (w_i d_(i,j) - alpha_i) $

sous la contrainte de capacité. `PricingSolver::Auto` choisit la programmation
dynamique lorsque capacités et demandes sont entières et la capacité ne dépasse
pas 100 000; sinon, il utilise un MILP HiGHS. Les variables binaires éventuelles
de ce MILP servent uniquement à choisir les clients d’une colonne : elles ne
rendent pas entière la solution du maître.
Le backend `Minknap` peut être demandé explicitement; il exige aussi des profits
de pricing entiers et refuse les données non représentables exactement plutôt
que de les arrondir. Cette version de Minknap est réservée à l’usage académique
non commercial.

Le mode par défaut ajoute une seule colonne par itération
(`multi_column = false`); `multi_column = true` ajoute au plus une colonne
négative par site. L’option `--batch-size N` sélectionne plutôt jusqu’aux
`N` meilleures colonnes de coût réduit exact négatif, toutes trouvées à
l’itération courante. Sur `pmed1`, un lot de 10 a convergé en 411 itérations
avec 4 179 colonnes et un temps mesuré de 11,0 s; le mode multi-colonne sans
limite a convergé en 222 itérations avec 8 464 colonnes et 10,9 s. Le lot de 5
a convergé en 671 itérations, 3 632 colonnes et 13,4 s. Ces mesures suggèrent
que 10 réduit le pool sans réduire le temps total; le comportement par défaut
reste inchangé.

Un pool complémentaire issu d’une affectation heuristique sur $p$ sites a
également été évalué sur `pmed1`. L’ajouter au pool courant conserve la
certification exacte, mais ralentit la convergence (286 itérations, 11 873
colonnes, 17,4 s contre 222 itérations, 8 464 colonnes, 10,9 s); le démarrage
avec ce seul pool n’a pas terminé en 180 s. Cette variante n’est donc pas
conservée.

Le lissage des duales est désactivé par défaut (`dual_smoothing = 1.0`) et peut
être activé avec `--dual-smoothing W`. Avec le maître HiGHS incrémental, le
mode multi-colonne sur `pmed1` a convergé avec $W = 0.5$ en 157 itérations,
5 899 colonnes et 5,68 s, contre 222 itérations, 8 464 colonnes et 10,87 s
sans lissage. Ce poids reste optionnel; le choix par défaut n’est pas changé.
Le coût réduit minimal est toujours recalculé avec les duales exactes avant
l’arrêt. Une nouvelle colonne guidée par les duales lissées reste admissible
dans le maître; le lissage ne constitue pas un certificat d’optimalité.

La tolérance par défaut est $10^(-3)$ et la limite est de 1 000 itérations.
Le certificat standard est $min_j bar(c)_j >= -"tolerance"$. Une borne
inférieure valide peut aussi être fournie : si elle coïncide avec l’objectif
du RMP à la tolérance près, cet objectif est certifié même si des coûts réduits
restent négatifs. L’option `--compact` calcule la relaxation compacte, qui
fournit une telle borne inférieure pour le maître de Dantzig-Wolfe. Le rapport
indique alors séparément si le pricing a convergé (`converged`), si l’objectif
est certifié (`objective_certified`), et le coût réduit final. L’égalité avec
la borne compacte certifie l’objectif sans certifier que le pricing a épuisé
toutes les colonnes négatives. Si la limite est atteinte sans certificat
d’objectif, celui-ci reste inconnu; l’objectif du RMP restreint seul n’est pas
l’optimum garanti du maître complet.

Mesure sur `pmed1` en mode multi-colonne : le pricing exact termine en 222
itérations (objectif 5 819, coût réduit final environ 0, 8 464 colonnes,
9,35 s). Avec la borne compacte, la génération s’arrête en 182 itérations
(objectif 5 819, coût réduit minimal -22,94, 8 206 colonnes, 8,28 s; calcul
de la relaxation compacte : 0,12 s). Le second mode certifie donc le même
objectif en environ 8,40 s au total, mais ne certifie pas l’absence d’autres
colonnes de coût réduit négatif.

== Résultats et visualisation

`run_benchmark` (`src/main.rs`) compare les objectifs LP de la formulation
compacte et de la génération de colonnes. Il affiche aussi les niveaux
$y_j$ non nuls. Le rapport SVG (`src/visualization.rs`) contient l’évolution de
l’objectif LP et du coût réduit minimum, le nombre de colonnes, l’état de
faisabilité et des barres d’ouverture et d’affectation fractionnaires.
Un rapport HTML interactif, écrit à côté du SVG, permet de parcourir les
solutions du maître à chaque itération avec un curseur. Les clients sont placés
à gauche et les entrepôts à droite, à des positions fixes; les liaisons
colorées montrent les affectations fractionnaires et leur épaisseur indique
leur poids.

L’exécution sans argument utilise les deux petites instances du dossier `data`
et écrit leurs rapports SVG et HTML dans `visualizations/`. Une instance OR-Library peut
être passée directement, par exemple :

```sh
cargo run -- data/orlib/pmed1.txt
cargo run -- --compact data/orlib/pmed1.txt
cargo run -- --batch-size 10 data/orlib/pmed1.txt
cargo run -- --multi-column --dual-smoothing 0.5 data/orlib/pmed1.txt
```

Pour utiliser Minknap sur les instances intégrées :

```sh
cargo run -- --pricing minknap
```

Les tests se lancent avec `cargo test`. Les tests OR-Library vérifient les
bornes LP sur `pmed1` à `pmed3` et comparent la génération de colonnes à la
formulation compacte sur des sous-instances de 12 sommets. Sur `pmed1` complet,
le coût réduit peut rester négatif après
1 000 itérations. Si l’objectif du RMP rejoint la borne de la relaxation
compacte, `--compact` certifie alors l’objectif LP sans prétendre que le
pricing a épuisé toutes les colonnes de coût réduit négatif.
