// Registry of Library main panel layouts ("views"), picked with the View
// dropdown. The sidebar group and the search box filter tracks before they
// reach a view, so both apply to every view.
//
// A future custom view would be a named instance of one of these layouts with
// its own saved settings.

import { useMemo, type ComponentType, type ReactNode } from "react";
import { TagSelect } from "../../components/TagSelect";
import { changeAlbumSort, sortByOptions, type VisibleTracks } from "../../hooks/useLibrary";
import { DATE_ADDED_SORT, useLibraryStore } from "../../store/libraryStore";
import { AlbumsView } from "./AlbumsView";
import { TracksView } from "./TracksView";

export interface LibraryViewProps {
  view: VisibleTracks;
  /** Shown instead of the list when there is nothing to show (no library, no matches). */
  empty: ReactNode | null;
}

export interface LibraryViewDefinition {
  id: string;
  label: string;
  /** Extra controls in the main toolbar while this view is active. */
  Toolbar?: ComponentType;
  Body: ComponentType<LibraryViewProps>;
}

/** Sort by entries that aren't tag names. */
const SORT_LABELS = { [DATE_ADDED_SORT]: "Date Added" };

/** Albums view: the order of album blocks. */
function AlbumSortPicker() {
  const albumSort = useLibraryStore((s) => s.albumSort);
  const tagNames = useLibraryStore((s) => s.tagNames);
  const options = useMemo(() => sortByOptions(tagNames), [tagNames]);
  return (
    <label className="toolbar-select">
      <span>Sort by</span>
      <TagSelect
        value={albumSort}
        options={options}
        labels={SORT_LABELS}
        onChange={(name) => void changeAlbumSort(name)}
      />
    </label>
  );
}

export const LIBRARY_VIEWS: LibraryViewDefinition[] = [
  { id: "albums", label: "Albums", Toolbar: AlbumSortPicker, Body: AlbumsView },
  { id: "tracks", label: "Tracks", Body: TracksView },
];
