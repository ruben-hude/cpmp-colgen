// Brouillon de rapport de projet — p-médian capacitaire et génération de colonnes
#set page(paper: "a4", margin: (x: 18mm, y: 17mm))
#set text(font: "Libertinus Serif", size: 10pt, lang: "fr", fill: rgb("#172033"))
#set par(justify: true, leading: 0.68em)
#set heading(numbering: "1.")
#set table(
  stroke: (x, y) => if y == 0 { 0.8pt + rgb("#cbd5e1") } else { 0.4pt + rgb("#e2e8f0") },
  inset: 5pt,
)

#let navy = rgb("#14233b")
#let blue = rgb("#2563eb")
#let teal = rgb("#0f8b8d")
#let amber = rgb("#d97706")
#let red = rgb("#c2413b")
#let muted = rgb("#526176")
#let pale-blue = rgb("#eff6ff")
#let pale-teal = rgb("#ecfdf5")
#let pale-amber = rgb("#fffbeb")

#let info-card(title, accent, body) = block(
  width: 100%,
  fill: white,
  stroke: (left: 4pt + accent, rest: 0.7pt + rgb("#d8e0eb")),
  radius: 5pt,
  inset: 9pt,
)[
  #text(weight: "bold", fill: accent)[#title]
  #v(3pt)
  #body
]

#let bar-row(label, value, maximum, color, suffix) = grid(
  columns: (34mm, 1fr, 20mm),
  gutter: 3mm,
  align: (left, left, right),
  [#text(size: 8.5pt)[#label]],
  box(width: 78mm * value / maximum, height: 7pt, fill: color)[],
  [#text(size: 8.5pt)[#value #suffix]],
)

#let stage(title, body, color) = block(
  width: 100%,
  fill: color.lighten(88%),
  stroke: 1pt + color,
  radius: 5pt,
  inset: 8pt,
)[
  #align(center)[
    #text(weight: "bold", fill: color)[#title]
    #v(3pt)
    #text(size: 8.5pt)[#body]
  ]
]

#align(center)[
  #text(size: 23pt, weight: "bold", fill: navy)[
    Résolution du p-médian capacitaire
  ]
  #linebreak()
  #text(size: 13pt, fill: teal)[
    Génération de colonnes, certification et mesures de performance
  ]
  #linebreak()
  #text(size: 9pt, fill: muted)[Brouillon de rapport de projet · 14 décembre 2026]
]

#v(8pt)
#block(
  width: 100%,
  fill: pale-blue,
  stroke: 0.8pt + rgb("#bfdbfe"),
  radius: 5pt,
  inset: 10pt,
)[
  #text(weight: "bold", fill: blue)[Résumé]
  Le projet implémente en Rust une relaxation linéaire du p-médian capacitaire
par génération de colonnes. Le diagnostic a montré que le temps était dominé
par la reconstruction du maître restreint, et non par le pricing. Le maître
HiGHS est maintenant réutilisé avec ajout incrémental de colonnes. Sur
`pmed1`, le pricing multi-colonne exact atteint l’objectif LP 5 819; un lot
limité à 10 colonnes par itération atteint le même certificat avec environ
la moitié des colonnes et un temps comparable. Le mode de borne compacte
certifie l’objectif plus tôt, mais ne certifie pas l’absence de colonnes
négatives.
]

= Contexte et objectif

Le problème étudié consiste à choisir exactement $p$ sites candidats et à
affecter tous les clients à ces sites, sous contraintes de capacité, en
minimisant les coûts fixes et d’affectation. L’instance comprend les ensembles
de clients $I$ et de sites $J$, les demandes $w_i$, les capacités $C_j$, les
coûts fixes $f_j$ et les coûts unitaires $d_(i,j)$.

La question initiale du projet était numérique autant qu’algorithmique :
pourquoi le solveur pouvait-il trouver un objectif plausible tout en continuant
à trouver des colonnes de coût réduit négatif, et comment l’accélérer sans
affaiblir la certification ?

#info-card(
  "Périmètre du résultat",
  amber,
  [
    Les formulations résolues dans ce projet sont des programmes linéaires.
    Une convergence LP certifiée ne signifie pas que le problème entier a été
    résolu.
  ],
)

= Modèle et méthode

== Formulation compacte

Les variables $y_j$ indiquent l’ouverture fractionnaire du site $j$ et
$x_(i,j)$ l’affectation fractionnaire du client $i$. La relaxation compacte
résolue par HiGHS est :

#align(center)[
  $ min sum_(j in J) f_j y_j + sum_(i in I) sum_(j in J) w_i d_(i,j) x_(i,j) $
  #v(3pt)
  $ sum_(j in J) x_(i,j) = 1 quad forall i in I $
  #v(2pt)
  $ sum_(j in J) y_j = p $
  #v(2pt)
  $ x_(i,j) <= y_j quad forall i in I, j in J $
  #v(2pt)
  $ sum_(i in I) w_i x_(i,j) <= C_j y_j quad forall j in J $
  #v(2pt)
  $ 0 <= x_(i,j), y_j <= 1 $
]

== Décomposition de Dantzig–Wolfe

Une colonne $k = (j, S_k)$ représente un site et un ensemble admissible de
clients. Son coût est
$c_k = f_j + sum_(i in S_k) w_i d_(i,j)$. Le maître restreint utilise les
colonnes actuellement générées $K'$ et des variables continues $z_k >= 0$ :

#align(center)[
  $ min sum_(k in K') c_k z_k $
  #v(3pt)
  $ sum_(k in K'(i)) z_k = 1 quad forall i in I $
  #v(2pt)
  $ sum_(k in K') z_k = p $
  #v(2pt)
  $ sum_(k in K'(j)) z_k <= 1 quad forall j in J $
]

Le coût réduit d’une colonne est
$overline(c)_k = c_k - sum_(i in S_k) alpha_i - beta - gamma_j$. À chaque
itération, le RMP fournit des duales; le pricing cherche des clusters de coût
réduit négatif. Ils sont ajoutés au pool, puis le RMP est résolu.

=== Choix du solveur de pricing : programmation dynamique ou Minknap

Le backend `auto` utilise la programmation dynamique lorsque les capacités et
les demandes sont entières et que la capacité ne dépasse pas 100 000; sinon, il
utilise le MILP HiGHS. La programmation dynamique accepte les profits
fractionnaires issus des duales, sans les arrondir. Minknap est disponible avec
`--pricing minknap`, mais exige que capacités, demandes et profits de pricing
soient entiers. Or ces profits valent $alpha_i - w_i d_(i,j)$ et les duales
$alpha_i$ sont généralement fractionnaires. Dans ce cas, le backend refuse les
valeurs au lieu de les arrondir, car un arrondi pourrait changer le meilleur
sous-ensemble et compromettre le certificat exact de coût réduit. Minknap peut
donc être intéressant pour des données compatibles, mais son efficacité n'a
pas été établie sur les duales fractionnaires de ce projet. Le profilage réalisé
sur `pmed1` montrait par ailleurs que le pricing ne représentait qu'une petite
part du temps total, dominé par le maître restreint.

#figure(
  block(
    width: 100%,
    fill: white,
    stroke: 0.8pt + rgb("#d8e0eb"),
    radius: 5pt,
    inset: 9pt,
  )[
    #grid(
      columns: (1fr, 9mm, 1fr, 9mm, 1fr),
      gutter: 3mm,
      stage("1 · Maître", [Résoudre le RMP et obtenir les duales], blue),
      align(center)[#text(size: 19pt, fill: muted)[→]],
      stage("2 · Pricing", [Chercher les meilleures colonnes négatives], teal),
      align(center)[#text(size: 19pt, fill: muted)[→]],
      stage("3 · Décision", [Ajouter un lot ou certifier], amber),
    )
    #v(6pt)
    #align(center)[
      #text(size: 8.5pt, fill: muted)[
        L’arrêt strict exige un pricing exact avec le coût réduit minimal
        supérieur ou égal à $-epsilon$.
      ]
    ]
  ],
  caption: [Boucle de génération de colonnes utilisée dans le projet.],
)

= Diagnostic et démarche expérimentale

== Hypothèses examinées

+ *Discordance entre solveurs de pricing.* Une comparaison programmation
  dynamique / MILP HiGHS sur les mêmes duales a donné les mêmes coûts réduits
  sur les cas testés. Cette hypothèse n’explique pas le défaut observé.
+ *Dégénérescence et choix des colonnes.* Les duales peuvent changer entre
  bases optimales; des colonnes négatives peuvent donc persister pendant
  plusieurs itérations sans que l’objectif progresse rapidement.
+ *Réutilisation du maître.* Le profilage a identifié la résolution du RMP
  comme le principal coût de calcul.
+ *Lissage dual.* Le poids fixe 0,5 avait auparavant modifié la convergence;
  le comportement dépendait également du backend et de la base utilisée.
+ *Arrondi des valeurs.* Aucun élément ne justifiait un arrondi général, qui
  aurait pu changer le problème continu.

== Référence historique

L’archive de logs fournie pour l’ancienne version montre une convergence exacte
de `pmed1` à l’itération 987 : objectif 5 819, coût réduit proche de zéro,
12 299 colonnes et environ 412 s. Cette référence a permis de distinguer la
convergence stricte du seul fait d’atteindre le bon objectif.

== Profilage avant réutilisation de HiGHS

Sur les 100 premières itérations de `pmed1`, la reconstruction du maître
occupait 13,771 s sur un temps total de 13,845 s; le pricing ne prenait que
0,052 s. Le RMP représentait environ 99,5 % du temps instrumenté. L’effort
d’optimisation s’est donc concentré sur la réutilisation du modèle maître.

#figure(
  block(
    width: 100%,
    fill: white,
    stroke: 0.8pt + rgb("#d8e0eb"),
    radius: 5pt,
    inset: 10pt,
  )[
    #text(weight: "bold", fill: navy)[Temps cumulé avant réutilisation du RMP · 100 itérations]
    #v(6pt)
    #bar-row("RMP", 13.771, 14, blue, "s")
    #v(3pt)
    #bar-row("Pricing", 0.052, 14, teal, "s")
    #v(3pt)
    #bar-row("Total", 13.845, 14, amber, "s")
  ],
  caption: [Le coût dominant était la reconstruction et la résolution du maître.],
)

= Modifications et résultats

== Maître HiGHS incrémental

Le modèle RMP n’est plus reconstruit à chaque itération. Il est résolu une
première fois, puis les colonnes sont ajoutées au modèle HiGHS existant et le
simplexe est relancé. L’interface de haut niveau ne fournissait pas de méthode
sûre évidente pour ce cycle; l’implémentation utilise donc `highs-sys` et le
FFI `unsafe`. Les statuts HiGHS, les valeurs primales et les duales sont
vérifiés, et la certification exacte reste active.

Un premier test de convergence a échoué parce qu’il utilisait le mode
mono-colonne : après 1 000 itérations, l’objectif était 6 341,948 et le coût
réduit final -384,115. Le cas de référence était multi-colonne. En répétant le
test avec cette configuration, la convergence exacte vers 5 819 a été
retrouvée.

== Comparaison des stratégies de colonnes

Sur `pmed1`, les comparaisons complètes donnent les résultats suivants :

#table(
  columns: (1.45fr, 0.8fr, 0.9fr, 0.9fr, 1.15fr),
  align: (left, right, right, right, left),
  table.header(
    [Stratégie],
    [Itérations],
    [Colonnes],
    [Temps],
    [Certificat],
  ),
  [Mono-colonne], [1 000], [1 300], [10,64 s], [Non convergé],
  [Multi-colonne], [222], [8 464], [10,87 s], [Exact],
  [Lot de 5], [671], [3 632], [13,39 s], [Exact],
  [Lot de 10], [411], [4 179], [10,99 s], [Exact],
)

#v(6pt)
#figure(
  block(
    width: 100%,
    fill: white,
    stroke: 0.8pt + rgb("#d8e0eb"),
    radius: 5pt,
    inset: 10pt,
  )[
    #text(weight: "bold", fill: navy)[Temps total des modes convergés sur `pmed1`]
    #v(6pt)
    #bar-row("Multi sans limite", 10.87, 14, blue, "s")
    #v(3pt)
    #bar-row("Lot de 5", 13.39, 14, amber, "s")
    #v(3pt)
    #bar-row("Lot de 10", 10.99, 14, teal, "s")
  ],
  caption: [Le lot de 10 réduit le pool à temps total comparable au multi-colonne.],
)

Le multi-colonne ajoute jusqu’à une colonne négative par site et par
itération, ce qui explique la croissance rapide de $|K|$. Le lot de 10 a
réduit le pool final d’environ 51 % par rapport au mode multi-colonne sans
limite, sans gain de temps significatif. Le lot de 5 a produit un pool plus
petit, mais a pris plus de temps.

== Initialisation et stabilisation

Une affectation heuristique sur $p$ sites a été ajoutée au pool initial pour
évaluation. Elle conservait l’objectif exact, mais ralentissait `pmed1` :
286 itérations, 11 873 colonnes et 17,4 s, contre 222 itérations, 8 464
colonnes et 10,9 s pour le pool d’origine. L’essai avec le seed seul n’a pas
terminé en 180 s. Cette variante a été abandonnée.

Le lissage dual reste désactivé par défaut (`W = 1`). Après le passage au RMP
incrémental, il a néanmoins été plus efficace dans les essais complets :

#table(
  columns: (1fr, 0.8fr, 0.9fr, 0.9fr),
  align: (left, right, right, right),
  table.header([Poids courant $W$], [Itérations], [Colonnes], [Temps]),
  [1,0 · aucun lissage], [222], [8 464], [10,87 s],
  [0,75], [176], [6 399], [8,86 s],
  [0,5], [157], [5 899], [5,68 s],
)

Le lissage est maintenant accessible avec `--dual-smoothing W`, en particulier
avec `--multi-column`. Il guide le pricing, mais le critère d’arrêt reste
calculé avec les duales exactes. Aucun algorithme proximal ou box-step
adaptatif supplémentaire n’a été retenu.

== Deux certificats, deux garanties

La comparaison suivante a été effectuée dans un run distinct; les temps sont
donc des mesures indicatives :

#table(
  columns: (1.25fr, 0.7fr, 0.8fr, 0.9fr, 0.75fr),
  align: (left, right, right, right, right),
  table.header(
    [Arrêt],
    [Itérations],
    [Objectif],
    [Coût réduit final],
    [Temps],
  ),
  [Pricing exact], [222], [5 819], [environ 0], [9,35 s],
  [Égalité borne compacte], [182], [5 819], [-22,945], [8,28 s],
)

Le calcul de la relaxation compacte a pris environ 0,12 s, soit 8,40 s au
total pour le second mode. Les deux modes certifient ici le même objectif LP.
Seul le pricing exact certifie qu’aucune autre colonne négative ne subsiste;
le coût réduit -22,945 dans le second mode l’illustre.

#grid(
  columns: (1fr, 1fr),
  gutter: 8pt,
  info-card(
    "Pricing exact",
    teal,
    [
      Certifie l’optimalité LP du maître complet lorsque le coût réduit minimal
      est supérieur ou égal à $-epsilon$.
    ],
  ),
  info-card(
    "Borne compacte (`--compact`)",
    amber,
    [
      Certifie l’objectif si la borne inférieure égale l’objectif courant du
      RMP. Ne certifie pas l’épuisement du pricing.
    ],
  ),
)

= Discussion

Les résultats montrent deux leviers distincts. La réutilisation incrémentale
du RMP répond au goulot d’étranglement du solveur; le choix du lot modifie le
compromis entre croissance du pool et nombre d’itérations. Le lissage dual à
0,5 a amélioré les mesures récentes, mais reste optionnel car une campagne
antérieure avait observé une régression avec ce réglage.

Les temps varient entre les campagnes. Les comparaisons d’algorithmes doivent
donc être lues avec leurs paramètres (mono ou multi-colonne, taille de lot,
lissage et critère d’arrêt) et non comme une comparaison universelle des
solveurs. En particulier, les mesures du pricing exact et de la borne compacte
ne s’arrêtent pas avec la même garantie.

Les valeurs ne sont pas arrondies systématiquement dans le modèle. Les
tolérances sont utilisées pour les tests numériques et les certificats; elles
ne remplacent pas le calcul exact du pricing.

= Conclusion

Le projet a rétabli une convergence exacte reproductible et réduit fortement
le coût du maître restreint grâce à sa réutilisation. Sur `pmed1`, le lot de
10 donne un pool environ deux fois plus petit à temps comparable au
multi-colonne sans limite. Le lissage à 0,5 est prometteur dans la version
incrémentale, mais demeure une option expérimentale. La borne compacte peut
accélérer la certification de l’objectif, à condition de ne pas la confondre
avec la convergence stricte du pricing.

*À compléter avant diffusion : nom de l’auteur, encadrant, date de campagne,
configuration matérielle et protocole de répétition des benchmarks.*

Les instances `pmed1` à `pmed3` sont chargées depuis `data/orlib/` et
proviennent de la
#link("https://people.brunel.ac.uk/~mastjjb/jeb/orlib/pmedinfo.html")[
  collection OR-Library de Beasley
].
