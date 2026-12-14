// Poster scientifique — génération de colonnes pour le p-médian capacitaire
#set page(
  paper: "a0",
  flipped: true,
  margin: (x: 22mm, y: 17mm),
  fill: rgb("#f4f7fb"),
)
#set text(size: 25pt, fill: rgb("#172033"))
#set par(justify: true, leading: 0.76em)

#let navy = rgb("#14233b")
#let blue = rgb("#2563eb")
#let teal = rgb("#0f8b8d")
#let amber = rgb("#d97706")
#let violet = rgb("#7c3aed")
#let red = rgb("#c2413b")
#let muted = rgb("#526176")

#let detail-card(title, accent, body) = block(
  width: 31cm,
  fill: white,
  stroke: (left: 8pt + accent, rest: 1.5pt + accent.lighten(55%)),
  radius: 10pt,
  inset: 16pt,
)[
  #text(size: 32pt, weight: "bold", fill: accent)[#title]
  #v(5pt)
  #body
]

#let step-card(number, title, accent, body) = block(
  width: 18cm,
  fill: accent.lighten(90%),
  stroke: 3pt + accent,
  radius: 13pt,
  inset: 15pt,
)[
  #align(center)[
    #text(size: 24pt, weight: "bold", fill: accent)[ÉTAPE #number]
    #v(4pt)
    #text(size: 29pt, weight: "bold", fill: navy)[#title]
    #v(5pt)
    #text(size: 22pt, fill: muted)[#body]
  ]
]

#let connector(accent, arrow) = align(center + horizon)[
  #text(size: 38pt, weight: "bold", fill: accent)[#arrow]
]

// En-tête
#block(
  width: 100%,
  fill: navy,
  radius: 14pt,
  inset: (x: 24pt, y: 16pt),
)[
  #grid(
    columns: (2fr, 1fr),
    gutter: 20pt,
    [
      #text(size: 43pt, weight: "bold", fill: white)[
        Génération de colonnes pour le problème du $p$-médian capacitaire
      ]
      #v(4pt)
      #text(size: 24pt, fill: rgb("#cbd5e1"))[
        Une décomposition en clusters pour résoudre la relaxation linéaire
      ]
    ],
    align(right)[
      #text(size: 24pt, weight: "bold", fill: white)[Projet de recherche]
      #v(4pt)
      #text(size: 21pt, fill: rgb("#cbd5e1"))[Prénom Nom]
      #linebreak()
      #text(size: 19pt, fill: rgb("#cbd5e1"))[Université · Laboratoire]
    ],
  )
]

#v(0.45cm)

// Contexte compact
#grid(
  columns: (1.2fr, 1fr),
  gutter: 14pt,
  [
    #block(
      width: 100%,
      fill: white,
      stroke: (left: 7pt + blue, rest: 1pt + rgb("#d8e0eb")),
      radius: 8pt,
      inset: 13pt,
    )[
      #text(size: 26pt, weight: "bold", fill: blue)[Problème]
      #h(8pt)
      Choisir exactement $p$ sites, servir tous les clients et respecter les
      capacités en minimisant les coûts fixes et d’affectation.
      #h(8pt)
      $ min quad sum_(j in J) f_j y_j + sum_(i in I) sum_(j in J) w_i d_(i,j) x_(i,j) $
    ]
  ],
  [
    #block(
      width: 100%,
      fill: white,
      stroke: (left: 7pt + teal, rest: 1pt + rgb("#d8e0eb")),
      radius: 8pt,
      inset: 13pt,
    )[
      #text(size: 26pt, weight: "bold", fill: teal)[Idée de la décomposition]
      #h(8pt)
      Une colonne est un cluster $(j, S)$ : un site et un sous-ensemble de
      clients admissible pour sa capacité. Le maître ne manipule qu’un pool
      courant $K' subset K$; le pricing cherche les colonnes manquantes.
    ]
  ],
)

#v(0.5cm)
#text(size: 34pt, weight: "bold", fill: navy)[
  Boucle algorithmique et vue éclatée de ses quatre étapes
]
#v(0.2cm)

// La colonne centrale forme le flux; chaque panneau latéral développe l’étape
// correspondante et lui est relié par une flèche de même couleur.
#grid(
  columns: (1fr, 2.1cm, 0.72fr, 2.1cm, 1fr),
  column-gutter: 0pt,
  row-gutter: 9pt,

  // Étape 1 — détail à gauche
  [
    #detail-card("01 · Construction du pool", blue)[
      Pour chaque site, une heuristique gloutonne ajoute les clients par distance
      croissante jusqu’à saturation de la capacité. Des colonnes singleton vers
      les deux sites les plus proches complètent le pool; les doublons sont retirés.
      #v(5pt)
      Des variables artificielles pénalisées par $"BIG_M" = 10^7$ permettent de
      résoudre le premier RMP, même si $K'_0$ est incomplet. Leur somme doit
      ensuite être inférieure à $10^(-6)$.
    ]
  ],
  [#connector(blue, "←")],
  [
    #align(center + horizon)[
      #step-card("01", "Initialiser", blue)[Pool initial admissible $K'_0$]
      #v(4pt)
      #text(size: 36pt, weight: "bold", fill: muted)[↓]
    ]
  ],
  [],
  [],

  // Étape 2 — détail à droite
  [],
  [],
  [
    #align(center + horizon)[
      #step-card("02", "Résoudre le RMP", teal)[LP restreint → duales $alpha_i, beta, gamma_j$]
      #v(4pt)
      #text(size: 36pt, weight: "bold", fill: muted)[↓]
    ]
  ],
  [#connector(teal, "→")],
  [
    #detail-card("02 · Maître restreint (RMP)", teal)[
      Chaque cluster $k in K'$ a une variable continue $z_k >= 0$ et un coût
      $c_k = f_(j_k) + sum_(i in S_k) w_i d_(i,j_k)$.
      #v(4pt)
      $ min & sum_(k in K') c_k z_k \
        "s.c." & sum_(k in K'(i)) z_k = 1, quad i in I \
        & sum_(k in K') z_k = p \
        & sum_(k in K'(j)) z_k <= 1, quad j in J $
      #v(4pt)
      Couverture des clients, cardinalité $p$ et au plus un cluster par site.
      Le RMP est continu : les $z_k$ peuvent être fractionnaires.
    ]
  ],

  // Étape 3 — détail à gauche
  [
    #detail-card("03 · Pricing : sac à dos 0–1", amber)[
      Pour chaque site $j$, sélectionner les clients qui minimisent le coût réduit :
      #v(4pt)
      $ bar(c)_j = f_j - beta - gamma_j + min_(u_i in {0,1}) sum_(i in I) (w_i d_(i,j) - alpha_i) u_i \
        "s.c." quad sum_(i in I) w_i u_i <= C_j $
      #v(4pt)
      Le mode automatique utilise la programmation dynamique si demandes et
      capacités sont entières (capacité au plus 100 000); sinon, le sous-problème
      est résolu en MILP avec HiGHS.
    ]
  ],
  [#connector(amber, "←")],
  [
    #align(center + horizon)[
      #step-card("03", "Pricer par site", amber)[Sac à dos 0–1 → meilleur cluster pour chaque $j$]
      #v(4pt)
      #text(size: 36pt, weight: "bold", fill: muted)[↓]
    ]
  ],
  [],
  [],

  // Étape 4 — détail à droite
  [],
  [],
  [
    #align(center + horizon)[
      #step-card("04", "Tester l’arrêt", violet)[
        $min_j bar(c)_j >= -epsilon$ ?
        Oui : solution LP · Non : ajouter puis revenir au RMP
      ]
    ]
  ],
  [#connector(violet, "→")],
  [
    #detail-card("04 · Arrêt et solution", violet)[
      Si $min_(j in J) bar(c)_j >= -epsilon$ ($epsilon = 10^(-6)$ par défaut),
      le critère de coût réduit certifie l’optimalité de la relaxation.
      #v(4pt)
      Sinon, le mode multi-colonnes ajoute au plus une colonne négative par site,
      puis revient au RMP. Le maître est résolu une dernière fois en LP continu :
      aucune résolution entière finale n’est lancée.
      #v(4pt)
      Limite de 1 000 itérations : `converged = false`. Si aucune nouvelle
      colonne distincte n’est ajoutable, le code marque `converged = true` comme
      repli numérique; vérifier le dernier coût réduit avant de conclure.
    ]
  ],
)

#v(0.25cm)
#block(
  width: 100%,
  fill: rgb("#fff1f0"),
  stroke: (left: 7pt + red, rest: 1pt + rgb("#f1c2bd")),
  radius: 8pt,
  inset: (x: 14pt, y: 8pt),
)[
  #align(center)[
    #text(size: 24pt, weight: "bold", fill: red)[
      ↶ Si $min_j bar(c)_j < -epsilon$ : ajouter les colonnes négatives et reprendre à l’étape 02
    ]
  ]
]

#v(0.25cm)
#align(center)[
  #text(size: 18pt, fill: muted)[
    Rust · HiGHS · Comparaison des objectifs LP · Visualisation des itérations, coûts réduits et affectations fractionnaires
  ]
]
