# Image Sorter user guide

[中文使用手册](user-guide.md)

Use **Save order** to keep your arrangement in the folder. Use **Export** when you want numbered copies for another viewer. The original filenames and image contents stay intact.

On macOS, use Command in place of Ctrl. Some keyboards also require Fn for function keys. The Apple silicon build is experimental and has not been manually tested. Windows builds are unsigned and may trigger Microsoft Defender SmartScreen. Verify the source and checksum before running a download.

## Try the example

Copy the entire `test_dir` folder, including its hidden files, to a writable location. Enter the copy's full path in **Folder** and click **Open**.

1. **Ordered 11** counts nine individual pictures and two groups. Open the fourth card, `Group_2`, and click **Up** to return. The sixth card, `Group_1`, contains nested groups. There are 13 pictures in all.
2. **Pending** contains two empty files, `error.png` and `failed.jpeg`. Both show **Invalid**. They exist on disk, so the status bar reports **Images 15** and no missing files.
3. Compare `export/05_Group_1_01_group_00.png` with `export_1/05_Group_1/01_group/00.png`. Both are copies of the same image. To start from scratch, copy only the 13 top-level `Screenshot_*.png` files to a new folder.

## Open a folder

Press Ctrl+L to select the path. Enter an absolute path or a path relative to the program's launch directory. On Windows, use the actual directory name on disk. A localized name in Explorer may differ.

| Action | Result |
| --- | --- |
| Up / Down arrow | Highlight a matching folder and update the gray suggestion |
| Left / Right arrow | Move the text cursor |
| Tab or click a suggestion | Complete the name and append a separator |
| Enter | Accept a highlighted suggestion if you used Up or Down. Otherwise open the typed path |
| Open | Always open the typed path, ignoring the suggestion |
| Esc | Dismiss suggestions or errors first, then cancel editing |
| F5 | Refresh suggestions while typing, or rescan the project in the workspace |

A green outline marks an edited address. A red outline indicates no match or a folder read error. The status bar shows the active folder. Editing the arrangement, undoing or redoing restores that address.

**Open** reads the saved record. **Refresh** discovers changes while preserving current edits and history. Cancel a scan to keep the current project. Supported extensions include JPEG, PNG, WebP, BMP, GIF and TIFF. The viewer shows the first frame of an animated GIF. Back up your record before accepting a format upgrade. Projects containing the additional WebP, BMP, GIF or TIFF extensions require record version 4 or later.

## Multiple projects in one folder

After opening a folder, click **Projects** below the toolbar. You can start with **Default**. To try a second arrangement of the same pictures, choose **Duplicate project**, enter a name and click **Create**. Each tab now has its own arrangement.

**New root project** and **Directory images** at the top of **Projects** apply to the whole folder. Click the triangle to expand or collapse a root. Click a name or the button on its right to open or switch projects. The bottom section names the current project. Its commands apply to that project even when its branch is collapsed.

- **New root project** scans the current folder using the Import settings and starts with pictures in Pending. Use **Subfolders** to include nested folders later.
- **Duplicate project** copies the active arrangement, including unsaved edits, groups, exclusions, missing entries, scan settings and the applied export pattern. The source stays open without saving or rescanning. The copy starts with fresh history. An existing album keeps its source and checks only its members.
- **Rename project** immediately updates the active project's name. Unsaved arrangement edits remain in the tab. Default has a fixed name. Choose a unique name within this folder.
- Click a project name or a tab to switch. Tabs stay in opening order. A blue outline marks the active tab. A **•** marks unsaved changes. Switching keeps selection, scroll position and history. Dragging between tabs is unavailable. The list shows an ID prefix. Hover to check the full ID.
- Click **×** to close a tab. Choose **Save and close**, **Discard** or **Cancel** if prompted. Closing a tab keeps its record on disk.

**Open** reads the last active project from disk. Local preferences keep up to 32 folder paths and named project IDs. Returning to Default clears the entry for that folder. If the project disappears, the app tries Default and shows a notice. A damaged record may offer recovery or another project.

## Create an album and remove members

1. In Default or another root project, select pictures or groups in Ordered, Pending or Excluded. Press Esc to clear the selection for an empty album.
2. Choose **Album → New album** and review the paths. Groups expand in display order by default. Select **Keep groups** to preserve their structure. Known missing pictures are marked and will remain members.
3. Enter a name and click **Create**. The album opens in a new tab with the selection in Pending. The source keeps its own edits, selection and history. Creating an album does not save the source.

**Refresh** and F5 check existing members only. Changes to the source and new files in the folder do not add pictures. Subfolders is unavailable in albums. Use **Add to album** or **Copy arrangement** from the linked source to bring in new members.

Moving an image to Excluded keeps it in the album and includes it in missing checks. To end membership, right-click a card in any panel, choose **Remove from album…**, review the list and click **Remove**. A selected card acts on the whole selection. An unselected card acts only on itself. Removing a group removes all its pictures. Empty groups disappear. Original files and other projects stay unchanged.

Undo the entire removal with Ctrl+Z while the tab remains open. If files changed while absent from the album, refresh after undoing. Refresh alone never brings removed members back.

## Use the same picture more than once

Right-click an image or group in Ordered or Pending and choose **Duplicate**. A selected card copies the whole selection in display order. An unselected card copies only itself. The copies appear selected after the last selected card. Groups retain their structure and can be edited independently. Both positions use the same original file.

- **Remove reference** removes only those positions and prunes empty groups. It is disabled if any picture would lose its last position. When only copies of the same picture are selected, right-click the one to keep and choose **Keep this one in selection**. Other positions outside the selection stay intact. Undo or redo the batch in one step.
- **Remove from album…** removes all positions for the affected pictures in that album. Review the total before confirming. Moving an image to Excluded keeps it in the album.
- **Images** and **New** count distinct pictures. Panel headers and **Selected** count cards. Export creates one file per Ordered image position. When a picture occurs more than once, the preview shows both the source and copy counts.

**Compatibility**   Without archived paths, the first duplicate prompts for confirmation. Cancel leaves the arrangement unchanged. Saving or auto-saving repeated references uses order format v5. Older builds cannot open it. Keep a separate copy of the old record before confirming if needed. The backup rotates on subsequent changes. Removing the last repeat allows the next save to use versions 1–4 again. The backup may still contain v5. Projects with archived paths use v6 even when there are repeated references.

If a **New album** selection contains repeated paths, review the warning. The default adds each picture once without groups. Select **Keep groups and repeated positions** to create a v5 album with the full selection. When importing a child folder’s order, only the first position of each new picture is inherited.

## Exclude repeated pictures

Drag one or more individual pictures to **Excluded**. When any picture occurs more than once, review the paths and counts. `1 of 3 dragged` means you dragged one of that picture’s three positions. Group cards cannot be dropped in Excluded.

- **Keep other positions** removes only the dragged references for pictures still used elsewhere in this project. A picture whose positions were all dragged still moves to Excluded once.
- **Exclude all positions** removes every position of each listed picture in Ordered and Pending, including nested and staged groups. Each picture goes into Excluded once, in order of first appearance in the drag.
- **Cancel** or Esc leaves the entire arrangement and selection unchanged.

For example, drag one of two copies of A along with the only copy of B. **Keep other positions** leaves the other A in place and excludes B. When you drag both copies of A and B, only exclusion and cancellation are available.

Empty groups disappear. Ctrl+Z restores every position and group in one step. Ctrl+Shift+Z redoes the batch. Dragging a picture back from Excluded moves a single position. Original files and other projects stay unchanged.

## Archive and restore pictures

Archiving hides excluded pictures in the current root or album. Originals and other projects stay unchanged. An archived picture remains a member of its album.

1. Move the pictures to **Excluded**. Right-click a picture or selection and choose **Archive…**, or click **Archive** in the panel header. The number on this button counts archived pictures.
2. On the **Excluded** tab, review thumbnails and paths. Right-clicking an unselected card preselects only that picture. Use **Select all** or enter a path in **Filter paths** and click **Select filtered**. The list includes the entire project regardless of the workspace album filter. Filtering out a row clears its check. Switching tabs resets the checks.
3. **Archive selected** appends the checked paths in order. **Cancel** or Esc leaves the project unchanged. Archived pictures disappear from panels, Find images and exports. Open and Refresh still check their paths and never import them as new pictures.
4. To recover pictures, click **Archive** in the Excluded header, open **Archived**, check the desired paths and click **Restore to Excluded**. The workspace filter clears. Excluded expands, with the restored pictures selected at the end in archive order. Drag them to Pending or Ordered as needed.

Ctrl+Z undoes a batch. Ctrl+Shift+Z redoes it. The status bar excludes archived pictures from Images and Missing. The archive reports missing paths separately. Restore them before relinking, cleaning up missing paths or removing album membership. Duplicate project includes the archive.

**Compatibility**   Saving or auto-saving an arrangement with archived pictures uses order format v6. Older builds cannot open it. Keep a separate backup before archiving. The automatic backup rotates. After restoring the last archived picture, the next save uses the appropriate version from 1 to 5.

## Browse directory images and change an album source

**Projects** lists each album under its root. Look under **Unavailable sources** for albums without a valid root and **Available backups** for recoverable records. **Default** keeps its own arrangement and scan settings. **Directory images** scans on demand without creating a tab or storing an arrangement. Albums using this shared source are marked **Unassigned**. They still open, refresh and save independently.

1. Choose **Projects → Directory images** from any tab. Click thumbnails or check paths. The scan includes up to 32 levels of subfolders, ignores saved arrangements and skips copies identified by export manifests. Hover over scan notices for details.
2. **Filter paths** matches relative paths regardless of case. **Select filtered** adds all matches to the selection. Changing the filter keeps existing selections. **Clear all** clears the entire selection.
3. Enter a name and click **Create album**. Selected images enter Pending in list order without groups. An empty selection creates an empty album. Cancel leaves the folder unchanged.

In an album, choose **Projects → Change source** to select Default, another available root or **Directory images (Unassigned)**. This also works when the old source is unavailable. The preview lists members outside the new source, including excluded and archived paths. It uses the current contents of open roots and a read-only opening scan for closed roots. This compares paths. Use Refresh to check for missing files.

**Save source** immediately saves the new relationship. Members, arrangement and undo history stay intact. Unsaved edits remain in the tab and Auto-save follows its usual schedule. Use Change source again to reverse the assignment.

## Show album references

In a root, choose **Album → Show album references** and pick one linked album. For an unassigned album, use **Show album references** in **Projects → Directory images**. No selection is required. Switching albums keeps the directory path filter and checked paths.

| Badge | Meaning |
| --- | --- |
| **In 2** | Two positions in the album across Ordered and Pending, including groups |
| **No** | The picture is absent from the album |
| **Excl** | The picture is an excluded member of the album |
| **Arch** | The picture is an archived member of the album |
| **2/3** | Two of the three distinct pictures in this source group belong to the album, including excluded and archived members. Narrow badges show a percentage |
| **…** or **?** | Loading or unavailable. Hover over **Unknown** for the reason |

Hover over a card or directory badge to see up to six positions. Group details give exact coverage, total album positions and the number of excluded pictures. Archived counts appear when nonzero. Repeated occurrences of the same path share the same badge. Missing files still count at their recorded positions.

Open albums reflect the current tab contents, including unsaved edits, undo and redo. Closed albums use a **Disk snapshot** without opening a tab. Returning to the root tab or refreshing the root updates the badges. Reload manually to check for external changes.

- In a root, look to the left of **Images / Selected** in the status bar. Click the album name to switch targets, **↻** to reload or **×** to hide references. Hover over the name for the full name and status. Select cards and click **Add to album** (**Add** in a narrow window) or the adjacent **▼ → Copy arrangement** to review them for this album. The **Album** menu still lets you pick a different target.
- In **Directory images**, use **Change album**, **Reload** and **Hide**. Both the path and reference filters apply. **Select filtered** adds the visible results to your checks. Hidden checks stay selected and are included when submitting.
- Open **All images ▼** to choose **Not in album**, **In album** (including excluded and archived members), **Repeated** (multiple positions in the album), **Excluded** (excluded in the album) or **Archived** (archived in the album). Switching targets, hiding references or a read failure clears the reference filter. Viewing and filtering leave projects and undo history intact.

In a root, panel headings show matching and total cards at the current level. Cards keep their original numbers. Hidden cards lose their selection. Marquee, Shift and Ctrl+A select only visible cards. **A group appears if any image matches. Selecting the group acts on the entire group.** Uncheck individual images during review. Enter a group or use **Find images** to see individual matches. Search starts with the current reference filter. Changing or resetting it in search affects only the results. Locating an image clears the workspace reference filter to reveal it.

## Add pictures to an existing album

In Default or another root, select cards in one panel, including staged groups in Pending or pictures in Excluded. Choose an action from **Album**. For an unassigned album use **Projects → Directory images**. Both actions there take checked paths in list order, including checks hidden by the filter. The directory list has no groups or repeated positions.

| Action | What goes to Pending | Pictures already in Ordered or Pending |
| --- | --- | --- |
| **Add to album** | One position per checked path, in first appearance order, without groups | Unchecked by default. Check to add one more reference |
| **Copy arrangement** | Selected cards in order, preserving group names, nesting and repeated positions | Checked by default. Copy the selected positions while keeping the existing ones |

1. When starting from the menu, choose one linked album. Open tabs include unsaved edits. Closed albums are read for review and stay closed if you cancel. Recover damaged records in Projects first.
2. In **Images**, check individual paths or use **New images**, **Add references** and **Restore excluded** for bulk choices. **Restore excluded** and **Restore archived** appear only for matching conflicts in this batch. Hover for the path, positions in the flattened selection and all locations in the target. Repeats count occurrences after the first. Missing files can still be included by path.
3. Excluded and archived members stay in place by default. Check a path to move it directly from Excluded or Archived into Pending on confirmation. Unchecking a path skips all its occurrences in this batch. Groups left empty are omitted. Existing Ordered and Pending positions stay intact.
4. Check **Pending preview** for the resulting positions and groups. For example, `Pending #2.1` is the first item in the second card’s group. Return to **Images** to adjust choices. Review skipped images, restorations, missing paths and any format upgrade. An empty batch cannot be submitted. When starting from the menu, **Choose another album** starts a fresh review.
5. **Switch to album after adding** starts checked. Uncheck it to stay on the current tab and open or update the target in the background. After a successful submission, this window remembers the choice for both actions. The option is hidden if the target is already active. Submitting from Directory images closes the directory list.
6. Confirm with **Add to Pending**, **Add new only** or **Copy to Pending**. The new cards are selected at the end of Pending. In the **target album tab**, Ctrl+Z undoes the entire batch, including restorations. Ctrl+Shift+Z redoes it. Save with Ctrl+S or your usual Auto-save setting. The source keeps its order and history. With **Not in album** active, newly added images disappear from the results and selection.

For a group containing `[a, b, b, c]` where a is already in the album and c is excluded, **Add new only** appends b once. **Copy to Pending** adds a group containing `[a, b, b]` by default. Check **Restore excluded** to include c in the group and remove it from Excluded.

## Reset an arrangement or remove a project

- **Reset order** on the project bar dissolves all groups in Ordered and Pending and sends their images to Pending in Import order. Check **Include Excluded** to bring excluded images back too. Archived pictures always stay archived. Click **Reset** and use Ctrl+Z to undo in one step. The project keeps its identity, album links, scan settings and export pattern.
- **Projects → Remove project** applies to named roots and albums. Save any edits first. If the root still has albums, open each listed album and use **Change source** to assign another root or leave it unassigned. Return to the root when done. When no albums are linked, click **Confirm removal**.
- To move all linked albums to **Directory images (Unassigned)**, click **Unassign all…**, review the list and click **Unassign all and remove**. Restore any linked albums that need recovery first. Each album saves only its source. Its members, unsaved edits and undo history stay intact.
- If a step fails, the root stays. **Saved** marks completed changes and **Pending** marks the remaining albums. Fix the issue and click **Retry removal** to continue. If the list of linked albums has changed, reopen Projects to review it. Cancel keeps any source changes already saved.
- Successful removal closes the tab and moves the record and backup to `.image_sorter/projects/removed-<id>/`. Originals and exports stay intact. Ctrl+Z cannot reverse this operation. To restore, close the app, back up the folder and move the files back into `projects/` under their original names only if both destinations are free. Remove the empty recovery folder afterward. To close a tab without removing a project, click **×**.

## Import and subfolders

- **Import** controls how newly discovered pictures are ordered. Choose natural filename order, modification time, creation time, size or extension and a direction. Creation time may differ from the date a photo was taken.
- **New first** puts new folders first and new individual pictures after any leading groups in Pending. Otherwise new items are appended. Existing items retain their relative order. Click **New** in the status bar to cycle through new items.
- **Sort** in the Pending header moves groups to the front in their existing order and sorts individual pictures. It leaves Ordered untouched.
- **Subfolders** lets you preview a scan before applying it. Depth 0 means the current folder only. Depth 1 includes direct subfolders. The maximum is 32. Depth counts physical directories, even if a child has an order record. Reducing the depth preserves items already in the project.
- **Use child orders on first import** uses a child's Ordered and Pending arrangement as a starting point and brings its excluded and archived items into the parent’s Excluded panel. The preview flags inherited archived paths. Parent and child records remain independent. Later additions to a known folder can appear in a separate `_new` group in Pending.
- Export manifests identify copies to skip by default. Unlisted files in an export folder remain eligible. Save the parent project to reuse its scan settings.

## Arrange and group

Drag pictures from **Pending** to **Ordered**. Drop at a card edge to insert, on open space to append, or at the center of another Ordered card to group. Drop an individual picture in **Excluded** to leave it out of the export. This keeps both its project record and the original file.

Click an Ordered group to enter it. Click an ancestor in the path or **Up** to go back. Dropping items on **Up** moves them out of the current group. Use **Group** or right-click a group to rename or ungroup. Double-click the current group name to edit it. F2 renames the sole selected Ordered group, or the current group if nothing is selected. Enter accepts and Esc cancels. Empty groups disappear and single-item groups remain.

Move a group to Pending to set it aside. **Split** removes one group level in place. Move the group back to Ordered to edit its contents. **Find images** can preview individual pictures inside a Pending group.

| Action | Result |
| --- | --- |
| Ctrl+click | Toggle one item |
| Shift+click / Ctrl+Shift+click | Select a range / add a range |
| Ctrl+A | Select the current level of the panel under the pointer |
| Drag from blank space | Replace the selection with the items in the rectangle |
| Click blank space or press Esc in the workspace | Clear selection. With no selection, Esc goes up a group level |

Select pictures and groups within one panel and level. Drag a selected card to move the selection in display order. Right-click a selection in Ordered to create a group. Blue marks selected items. The orange outline marks the browsing position independently.

## View and find pictures

- Click a picture to preview. Use Left and Right to browse, Home and End to jump, the wheel to zoom and drag to pan. Double-click a loaded picture to toggle zoom. **Fit to window** centers the whole picture. Esc returns to the workspace.
- Press Space or choose **Preview selection** to limit browsing to a selection. Ordered groups expand for viewing. Pending groups are skipped. **Show in group** opens the containing group and clears the previous selection.
- Press Ctrl+F or click **Find images**. Combine a name, relative path or group search with panel, status and format filters. **File headers** checks the detected format and enables **Mismatch** and **Unknown**. It does not validate the whole file.
- Preview a result to browse only matches. **Locate** returns to the corresponding card or its Pending group. Results are read-only. **Reset** clears filters.
- Adjust **Hover preview** in **View**. Hovering over a card can also reveal a full name or a load error. A preview may briefly use the thumbnail while loading the larger image.

## Save, recover and maintain

Ctrl+S saves the active tab. Default uses `.image_sorter.json`. Named records use `.image_sorter/projects/<id>.json`. Back up both the default record and the entire hidden `.image_sorter/` folder with your pictures and subfolders. Do not edit the same project in two instances. If the record changed outside the app, saving stops to protect the other version.

- With multiple tabs open, click **Save all** on the project bar to save every changed tab, including settings-only changes. **Save results** lists successes and failures. A retry skips tabs with no remaining changes.
- **Auto-save** is off by default. Each tab saves independently about three seconds after its last order edit or import. Switching tabs keeps the timer running. Dialogs defer writes until dismissed. Turning Auto-save off stops pending saves. Turning it back on starts a fresh timer for each tab with unsaved order edits.
- A **!** marks a failed save. Click **Save failed** to see which tabs are affected and why. Auto-save pauses for those tabs only. After resolving the issue, retry with **Save order** or **Save all**. A successful save clears the pause. To keep both your edits and the version on disk, use **Projects → Duplicate project** before reopening the original.
- Selecting or browsing does not create edits. Ctrl+Z and Ctrl+Shift+Z undo and redo up to 40 editing steps. History is session-only.
- When opening a folder or quitting, review all unsaved tabs. A failed save keeps edits open. Successful saves remain in effect. A changed export pattern alone does not start auto-save.
- Each project keeps the previous valid version alongside its record with a `.bak` suffix. Look under **Projects → Available backups** and click **Restore and open** for a named project. Recovery preserves the backup and keeps a separate copy of the damaged record. Cancel to leave the files unchanged. If the main record is missing or damaged, the app may offer to restore a valid backup. Unsupported newer versions are protected. Keep a separate backup of your images.
- **Missing 7 (10)** means seven missing pictures affect ten positions. The number in parentheses appears only when these counts differ. Click **Missing** to review and locate individual positions.
- For a missing picture, restore the original path and refresh, or find the replacement in Pending after refreshing. Click **Missing**, select the old record and use **Relink** to put the replacement in its place. Relink replaces all positions of that missing picture in this project. Only Pending pictures with one position can be used as replacements. Save the updated path. The removal review lists all positions of the selected paths. Removing missing records affects the project only. Batch removal is one undo step.

## Export numbered copies

1. Only Ordered pictures are exported. Resolve any missing Ordered files first. Choose **Export** and select **Flat** for one directory or **Folders** for a directory per group.
2. The default `a2b3` starts at `aa000`. The demo uses `a0b2`, starting at `00`. Numbering starts over inside each group. **Keep original name** appends the original name. An export manifest can help avoid repeated prefixes. Searching above the working folder for a manifest is optional.
3. **Include order record** creates an independent project referring to the copies. Select a new destination with an existing parent. Even an empty directory cannot be overwritten. Use **Find free name** if necessary.
4. Click **Preview**, check the paths, then **Export copies**. Changing options requires another preview. You can cancel during copying. After a successful export, save the source project to remember a changed pattern.

Use **Help** or F1 for shortcuts and the version. **License** displays the MIT text offline. **GitHub** opens the repository in your browser. The download includes build details in `BUILD.txt` and third-party notices in `THIRD-PARTY.txt`.
