# BenchUp · Composants dans Design

Ouvrir **a-components.html** dans un navigateur de bureau. Les autres étapes de la série A ouvrent leurs propres exemples. Les noms des commandes sont en anglais comme dans ces écrans. Le bouton **Reset scene** rétablit le caisson et conserve les modèles maison. La sauvegarde locale dépend du navigateur, du chemin du fichier et du profil.

## Parcours à essayer

1. Faire glisser **Inset drawer** sur B ou cliquer sur **+ B**. Dans l’inspecteur, essayer **Gap** 6 mm, **Repeat** 3 et **Depth** 360 mm. Manœuvrer **Open top**. Tourner en faisant glisser le fond de la vue, zoomer à la molette, puis revenir avec **Home**. Le mode **X-ray** révèle les côtés.
2. Sélectionner les tiroirs en noyer à gauche. Choisir **Save as component…** dans l’inspecteur ou au clic droit. Nommer le modèle *Atelier*. Décocher **Depth** pour imposer la profondeur, laisser **Gap** et **Repeat** accessibles. Essayer **Bottom × 2**, puis **W / 2** pour la poignée. Les largeurs de 420 et 360 mm donnent 210 et 180 mm. **W / 0** bloque la sauvegarde. Valider avec **Save model**.
3. Choisir *Atelier* dans **My components** et l’insérer en C. Passer C à deux tiroirs. A en conserve trois. Choisir **Edit shared model…** et changer le matériau. A et C montrent le changement, B reste intact. **Cancel** abandonne l’aperçu. **Update 2 linked** le valide. **Make unique** détache la sélection. Recharger pour vérifier la restauration.
4. Réinitialiser la scène. Chercher *door*, appuyer sur Entrée et cliquer sur C. Appliquer **Square knob** à C. Essayer **Adjustable shelf** en B. Les flèches de l’en-tête annulent et rétablissent les modifications.

## Décision proposée

Rester dans Design. Dans le client, le bouton + de la liste des pièces est déjà associé à la recherche et au placement de composants. Le prototype démarre avec cette bibliothèque ouverte. Conserver les pièces du projet accessibles pendant le placement. L’inspecteur suit la sélection. Réserver les règles à la création et à l’édition explicite du modèle. Les paramètres exposés appartiennent à chaque insertion. Une modification partagée annonce combien d’assemblages seront touchés. Pour un futur usage entre projets, conserver une version du modèle dans chaque document et proposer la mise à jour à l’ouverture.

Les gabarits et les modèles maison partagent le même geste de placement. La séparation par provenance évite de modifier un original livré avec BenchUp. Le clic droit accélère les opérations déjà visibles. La création à partir de tiroirs existants illustre une reconnaissance guidée. Dans un vrai projet, demander de confirmer les façades, l’axe et les appuis lorsque la géométrie est ambiguë.

## Périmètre

Étude HTML isolée. Reprise de la structure de a-workshop-flow.html et des liens de a-materials.html. Les ressources communes workshop.css, stages.js, theme.js, icons.js et model.js sont chargées directement. La vue orthographique SVG BenchView est celle des maquettes. Aucune modification du rendu GPU de l’application. Trois ouvertures connues, un gabarit de caisson fixe, modèles maison limités aux tiroirs. La formule accepte une constante ou W suivi d’une opération et d’un nombre. Il n’y a ni solveur général, ni analyse de géométrie importée, ni validation de fabrication. Les autres écrans ne partagent pas le document. La version HTML autonome contient les ressources communes et reste dans Design.

## Références d’usage

- [SketchUp · Editing Components](https://help.sketchup.com/en/sketchup/editing-components) distingue définition commune et copie unique. Ici, les réglages locaux sont possibles sans rompre le lien.
- [Onshape · Configurations](https://cad.onshape.com/help/Content/PartStudio/part_studio_and_assembly_configurations.htm) illustre les variantes configurables de pièces et assemblages. Ici, seuls les réglages choisis par l’auteur apparaissent lors de l’utilisation.
- [Fusion · Parameters reference](https://help.autodesk.com/cloudhelp/ENU/Fusion-Model/files/GUID-76272551-3275-46C4-AE4D-10D58B408C20.htm) rapproche expression et valeur calculée. Ici, la règle est vérifiée sur les trois ouvertures en même temps.
