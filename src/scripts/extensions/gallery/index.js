import {
    eventSource,
    this_chid,
    characters,
    getRequestHeaders,
    event_types,
    animation_duration,
    animation_easing,
} from '../../../script.js';
import { groups, selected_group } from '../../group-chats.js';
import { loadFileToDocument, getBase64Async, getSanitizedFilename, saveBase64AsFile, getFileExtension, getVideoThumbnail, clamp } from '../../utils.js';
import { loadMovingUIState } from '../../power-user.js';
import { dragElement } from '../../RossAscends-mods.js';
import { SlashCommandParser } from '../../slash-commands/SlashCommandParser.js';
import { SlashCommand } from '../../slash-commands/SlashCommand.js';
import { ARGUMENT_TYPE, SlashCommandNamedArgument } from '../../slash-commands/SlashCommandArgument.js';
import { DragAndDropHandler } from '../../dragdrop.js';
import { commonEnumProviders } from '../../slash-commands/SlashCommandCommonEnumsProvider.js';
import { t, translate } from '../../i18n.js';
import { Popup } from '../../popup.js';
import { deleteMediaFromServer } from '../../chats.js';
import { MEDIA_REQUEST_TYPE, VIDEO_EXTENSIONS } from '../../constants.js';

const isVideo = (/** @type {string} */ url) => VIDEO_EXTENSIONS.some(ext => new RegExp(`.${ext}$`, 'i').test(url));
const extensionFolderPath = 'scripts/extensions/gallery/';
/** @type {Promise<void> | undefined} */
let galleryAssets;
let galleryOpenRequest = 0;
/** @type {{panel: JQuery<HTMLElement>, refresh: () => Promise<void>, dispose: () => void, closing: boolean} | undefined} */
let activeGallery;
let deleteModeActive = false;


// Remove all draggables associated with the gallery
$('#movingDivs').on('click', '.dragClose', function () {
    const relatedId = $(this).data('related-id');
    if (!relatedId) return;
    if (relatedId === 'gallery') {
        closeGallery(true);
        return;
    }
    const relatedElement = $(`#movingDivs > .draggable[id="${relatedId}"]`);
    relatedElement.transition({
        opacity: 0,
        duration: animation_duration,
        easing: animation_easing,
        complete: () => {
            relatedElement.remove();
        },
    });
});

function closeGallery(animate = false) {
    galleryOpenRequest++;
    const gallery = activeGallery;
    if (!gallery) return;
    const remove = () => {
        if (activeGallery !== gallery) return;
        gallery.dispose();
        gallery.panel.remove();
        activeGallery = undefined;
    };
    if (!animate) {
        remove();
    } else if (!gallery.closing) {
        gallery.closing = true;
        gallery.panel.transition({
            opacity: 0,
            duration: animation_duration,
            easing: animation_easing,
            complete: remove,
        });
    }
}

const SORT = Object.freeze({
    NAME_ASC: { value: 'nameAsc', field: 'name', order: 'asc', label: t`Name (A-Z)` },
    NAME_DESC: { value: 'nameDesc', field: 'name', order: 'desc', label: t`Name (Z-A)` },
    DATE_DESC: { value: 'dateDesc', field: 'date', order: 'desc', label: t`Newest` },
    DATE_ASC: { value: 'dateAsc', field: 'date', order: 'asc', label: t`Oldest` },
});

const defaultSettings = Object.freeze({
    folders: {},
    sort: SORT.DATE_ASC.value,
});

/**
 * Initializes the settings for the gallery extension.
 */
function initSettings() {
    let shouldSave = false;
    const context = SillyTavern.getContext();
    if (!context.extensionSettings.gallery) {
        context.extensionSettings.gallery = structuredClone(defaultSettings);
        shouldSave = true;
    }
    for (const key of Object.keys(defaultSettings)) {
        if (!Object.hasOwn(context.extensionSettings.gallery, key)) {
            context.extensionSettings.gallery[key] = structuredClone(defaultSettings[key]);
            shouldSave = true;
        }
    }
    if (shouldSave) {
        context.saveSettingsDebounced();
    }
}

/**
 * Retrieves the gallery folder for a given character.
 * @param {Character} char Character data
 * @returns {string} The gallery folder for the character
 */
function getGalleryFolder(char) {
    return SillyTavern.getContext().extensionSettings.gallery.folders[char?.avatar] ?? char?.name;
}

/**
 * Retrieves a list of gallery items based on a given URL. This function calls an API endpoint
 * to get the filenames and then constructs the item list.
 *
 * @param {string} url - The base URL to retrieve the list of images.
 * @returns {Promise<Array>} - Resolves with an array of gallery item objects, rejects on error.
 */
async function getGalleryItems(url) {
    const sortValue = getSortOrder();
    const sortObj = Object.values(SORT).find(it => it.value === sortValue) ?? SORT.DATE_ASC;
    const response = await fetch('/api/images/list', {
        method: 'POST',
        headers: getRequestHeaders(),
        body: JSON.stringify({
            folder: url,
            sortField: sortObj.field,
            sortOrder: sortObj.order,
            type: MEDIA_REQUEST_TYPE.IMAGE | MEDIA_REQUEST_TYPE.VIDEO,
        }),
    });
    if (!response.ok) {
        throw new Error(`Could not list gallery images (HTTP ${response.status})`);
    }

    url = await getSanitizedFilename(url);

    const data = await response.json();
    const items = [];

    for (const file of data) {
        const item = {
            src: `user/images/${url}/${file}`,
            srct: `user/images/${url}/${file}`,
            title: '', // Optional title for each item
        };

        if (isVideo(file)) {
            try {
                // 150px of max height with some allowance for various aspect ratios
                const maxSide = Math.round(150 * 1.5);
                item.srct = await getVideoThumbnail(item.src, maxSide, maxSide);
            } catch (error) {
                console.error('Failed to generate video thumbnail for gallery:', error);
            }
        }

        items.push(item);
    }

    return items;
}

/**
 * Retrieves a list of gallery folders. This function calls an API endpoint
 * @returns {Promise<string[]>} - Resolves with an array of gallery folders.
 */
async function getGalleryFolders() {
    try {
        const response = await fetch('/api/images/folders', {
            method: 'POST',
            headers: getRequestHeaders({ omitContentType: true }),
        });

        if (!response.ok) {
            throw new Error(`HTTP error. Status: ${response.status}`);
        }
        const data = await response.json();
        return data;
    } catch (error) {
        console.error('Failed to fetch gallery folders:', error);
        return [];
    }
}

/**
 * Deletes a gallery item based on the provided URL.
 * @param {string} url - The URL of the image to be deleted.
 */
async function deleteGalleryItem(url) {
    const isDeleted = await deleteMediaFromServer(url, false);
    if (isDeleted) {
        toastr.success(t`Image deleted successfully.`);
    }
}

/**
 * Sets the sort order for the gallery.
 * @param {string} order Sort order
 */
function setSortOrder(order) {
    const context = SillyTavern.getContext();
    context.extensionSettings.gallery.sort = order;
    context.saveSettingsDebounced();
}

/**
 * Retrieves the current sort order for the gallery.
 * @returns {string} The current sort order for the gallery.
 */
function getSortOrder() {
    return SillyTavern.getContext().extensionSettings.gallery.sort ?? defaultSettings.sort;
}

/**
 * @param {JQuery<HTMLElement>} gallery - The thumbnail container.
 * @param {Array<Object>} items - Images to display.
 * @param {(items: Array) => void} onThumbnailOpen - Action for a selected thumbnail.
 */
function renderGallery(gallery, items, onThumbnailOpen) {
    // Exposed defaults for future tweaking
    const thumbnailHeight = 150;
    const paginationVisiblePages = 5;
    const paginationMaxLinesPerPage = 2;
    const galleryMaxRows = clamp(Math.floor((window.innerHeight * 0.9 - 75) / thumbnailHeight), 1, 10);

    gallery.nanogallery2({
        'items': items,
        thumbnailWidth: 'auto',
        thumbnailHeight: thumbnailHeight,
        paginationVisiblePages: paginationVisiblePages,
        paginationMaxLinesPerPage: paginationMaxLinesPerPage,
        galleryMaxRows: galleryMaxRows,
        galleryPaginationTopButtons: false,
        galleryNavigationOverlayButtons: true,
        galleryPaginationMode: 'rectangles',
        // Initialize before a close or another refresh can destroy the instance.
        galleryRenderDelay: 0,
        galleryTheme: {
            navigationBar: { background: 'none', borderTop: '', borderBottom: '', borderRight: '', borderLeft: '' },
            navigationBreadcrumb: { background: '#111', color: '#fff', colorHover: '#ccc', borderRadius: '4px' },
            navigationFilter: { color: '#ddd', background: '#111', colorSelected: '#fff', backgroundSelected: '#111', borderRadius: '4px' },
            navigationPagination: { background: '#111', color: '#fff', colorHover: '#ccc', borderRadius: '4px' },
            thumbnail: { background: '#444', backgroundImage: 'linear-gradient(315deg, #111 0%, #445 90%)', borderColor: '#000', borderRadius: '0px', labelOpacity: 1, labelBackground: 'rgba(34, 34, 34, 0)', titleColor: '#fff', titleBgColor: 'transparent', titleShadow: '', descriptionColor: '#ccc', descriptionBgColor: 'transparent', descriptionShadow: '', stackBackground: '#aaa' },
            thumbnailIcon: { padding: '5px', color: '#fff', shadow: '' },
            pagination: { background: '#181818', backgroundSelected: '#666', color: '#fff', borderRadius: '2px', shapeBorder: '3px solid var(--SmartThemeQuoteColor)', shapeColor: '#444', shapeSelectedColor: '#aaa' },
        },
        galleryDisplayMode: 'pagination',
        fnThumbnailOpen: onThumbnailOpen,
        fnThumbnailInit: function (/** @type {JQuery<HTMLElement>} */ $thumbnail, /** @type {{src: string}} */ item) {
            if (!item?.src) return;
            $thumbnail.attr('title', String(item.src).split('/').pop());
        },
    });
}

/** @param {JQuery<HTMLElement>} gallery */
function destroyGallery(gallery) {
    const state = gallery.nanogallery2('data')?.gallery;
    // NanoGallery 3.0.5 leaves image-load callbacks active. Invalidate their album
    // before destroy clears its item array.
    if (state) state.albumIdx = -1;
    gallery.nanogallery2('destroy');
}

/**
 * @returns {Promise<void>}
 */
async function showCharGallery() {
    try {
        if (activeGallery && !activeGallery.closing) {
            await activeGallery.refresh();
            return;
        }
        if (activeGallery) closeGallery();
        const request = ++galleryOpenRequest;
        const url = selected_group || (this_chid !== undefined && getGalleryFolder(characters[this_chid]));
        if (!url) return;
        galleryAssets ??= Promise.all([
            loadFileToDocument(`${extensionFolderPath}nanogallery2.woff.min.css`, 'css'),
            loadFileToDocument(`${extensionFolderPath}jquery.nanogallery2.min.js`, 'js'),
        ]).then(() => {
            toastr.info('Images can also be found in the folder `user/images`', 'Drag and drop images onto the gallery to upload them', { timeOut: 6000 });
        }).catch(error => {
            galleryAssets = undefined;
            throw error;
        });
        const [items, folders] = await Promise.all([getGalleryItems(url), getGalleryFolders(), galleryAssets]);
        if (request !== galleryOpenRequest) return;
        deleteModeActive = false;
        makeMovable(url, folders, items);
    } catch (error) {
        console.error(error);
    }
}

/**
 * Uploads a given file to a specified URL.
 * Once the file is uploaded, it provides a success message using toastr,
 * lets the caller refresh the open gallery.
 *
 * @param {File} file - The file object to be uploaded.
 * @param {string} url - The URL indicating where the file should be uploaded.
 * @returns {Promise<void>} - Promise representing the completion of the file upload and gallery refresh.
 */
async function uploadFile(file, url) {
    try {
        // Convert the file to a base64 string
        const fileBase64 = await getBase64Async(file);
        const base64Data = fileBase64.split(',')[1];
        const extension = getFileExtension(file);
        const path = await saveBase64AsFile(base64Data, url, '', extension);

        toastr.success(t`File uploaded successfully. Saved at: ${path}`);
    } catch (error) {
        console.error('There was an issue uploading the file:', error);

        // Replacing alert with toastr error notification
        toastr.error(t`Failed to upload the file.`);
    }
}

/**
 * Creates a new draggable container based on a template.
 * This function takes a template with the ID 'generic_draggable_template' and clones it.
 * The cloned element has its attributes set, a new child div appended, and is made visible on the body.
 * @param {string} url - The URL of the image source.
 * @param {string[]} folders - Folders available to autocomplete.
 * @param {Array<Object>} items - Initial thumbnails.
 */
function makeMovable(url, folders, items) {
    console.debug('making new container from template');
    const id = 'gallery';
    const template = $('#generic_draggable_template').html();
    const newElement = $(template);
    newElement.css({ 'background-color': 'var(--SmartThemeBlurTintColor)', 'opacity': 0 });
    newElement.attr('forChar', id);
    newElement.attr('id', id);
    newElement.find('.drag-grabber').attr('id', `${id}header`);
    let gallery = $('<div id="dragGallery"></div>');
    let refreshRequest = 0;
    /** @typedef {{destination: {folder: string, save: () => void} | null, errorTitle: string}} GalleryFolderChange */
    /** @type {GalleryFolderChange | undefined} */
    let pendingFolder;
    const isOpen = () => activeGallery?.panel === newElement && !activeGallery.closing;
    const canUseItems = () => isOpen() && !pendingFolder;

    async function refresh(resetDeleteMode = false) {
        if (!isOpen()) return;
        if (resetDeleteMode) setDeleteMode(false);
        const change = pendingFolder;
        // Remember the sort selection while the requested folder is being sanitized.
        if (change && !change.destination) return;
        const folder = change?.destination?.folder ?? url;
        const request = ++refreshRequest;
        try {
            const newItems = await getGalleryItems(folder);
            if (request !== refreshRequest || !isOpen()) return;
            destroyGallery(gallery);
            // A pending image decode may still complete on the old NanoGallery instance.
            const nextGallery = $('<div id="dragGallery" class="drop_target"></div>');
            gallery.replaceWith(nextGallery);
            gallery = nextGallery;
            renderGallery(gallery, newItems, onThumbnailOpen);
            if (change?.destination) {
                change.destination.save();
                url = folder;
                galleryFolderInput.value = url;
                pendingFolder = undefined;
            }
        } catch (error) {
            if (request !== refreshRequest || !isOpen()) return;
            if (change) {
                await recoverFolder(change.errorTitle, error);
            } else {
                console.error('Failed to refresh gallery:', error);
            }
        }
    }

    async function recoverFolder(title, error) {
        pendingFolder = undefined;
        gallery.removeAttr('aria-busy');
        galleryFolderInput.value = url;
        console.error(title, error);
        toastr.error(error?.message || t`Unknown error`, title);
        // Apply a sort selection or an upload made while the directory was changing.
        await refresh();
    }

    /**
     * @param {() => Promise<{folder: string, save: () => void}> | {folder: string, save: () => void}} prepare
     * @param {string} errorTitle
     */
    async function changeFolder(prepare, errorTitle) {
        if (!isOpen()) return;
        /** @type {GalleryFolderChange} */
        const change = { destination: null, errorTitle };
        pendingFolder = change;
        refreshRequest++;
        gallery.attr('aria-busy', 'true');
        galleryFolderInput.value = url;
        try {
            const destination = await prepare();
            if (pendingFolder !== change || !isOpen()) return;
            if (!destination.folder) throw new Error('Folder name cannot be empty');
            change.destination = destination;
            await refresh(true);
        } catch (error) {
            if (pendingFolder === change && isOpen()) await recoverFolder(errorTitle, error);
        }
    }

    async function uploadFiles(files, fromFileInput = false) {
        if (!files.length || !canUseItems()) return;
        const destination = url;
        for (const file of files) {
            await uploadFile(file, destination);
        }
        if (url === destination && canUseItems()) await refresh(fromFileInput);
    }

    const onThumbnailOpen = selected => {
        if (!canUseItems()) return;
        const selectedGallery = gallery;
        viewWithDragbox(selected, refresh, () => canUseItems() && gallery === selectedGallery);
    };
    const dragTitle = newElement.find('.dragTitle');
    dragTitle.addClass('flex-container justifySpaceBetween alignItemsBaseline');
    const titleText = document.createElement('span');
    titleText.textContent = t`Image Gallery`;
    dragTitle.append(titleText);

    // Create a container for the controls
    const controlsContainer = document.createElement('div');
    controlsContainer.classList.add('flex-container', 'alignItemsCenter');

    const sortSelect = document.createElement('select');
    sortSelect.classList.add('gallery-sort-select');

    for (const sort of Object.values(SORT)) {
        const option = document.createElement('option');
        option.value = sort.value;
        option.textContent = sort.label;
        sortSelect.appendChild(option);
    }

    sortSelect.addEventListener('change', async () => {
        const selectedOption = sortSelect.options[sortSelect.selectedIndex].value;
        setSortOrder(selectedOption);
        await refresh(true);
    });

    sortSelect.value = getSortOrder();
    controlsContainer.appendChild(sortSelect);

    // Create the "Add Image" button
    const addImageButton = document.createElement('div');
    addImageButton.classList.add('menu_button', 'menu_button_icon', 'interactable');
    addImageButton.title = 'Add Image';
    addImageButton.innerHTML = '<i class="fa-solid fa-plus fa-fw"></i><div>Add Image</div>';

    // Create a hidden file input
    const fileInput = document.createElement('input');
    fileInput.type = 'file';
    fileInput.accept = 'image/*,video/*';
    fileInput.multiple = true;
    fileInput.style.display = 'none';

    // Trigger file input when the button is clicked
    addImageButton.addEventListener('click', () => {
        if (canUseItems()) fileInput.click();
    });

    // Handle file selection
    fileInput.addEventListener('change', async () => {
        const files = Array.from(fileInput.files ?? []);
        fileInput.value = '';
        await uploadFiles(files, true);
    });

    controlsContainer.appendChild(addImageButton);
    dragTitle.append(controlsContainer);
    newElement.append(fileInput); // Append hidden file input to the main element

    // add no-scrollbar class to this element
    newElement.addClass('no-scrollbar');

    // get the close button and set its id and data-related-id
    const closeButton = newElement.find('.dragClose');
    closeButton.attr('id', `${id}close`);
    closeButton.attr('data-related-id', `${id}`);

    const topBarElement = document.createElement('div');
    topBarElement.classList.add('flex-container', 'alignItemsCenter');

    const onChangeFolder = async (/** @type {Event} */ e) => {
        if (e instanceof KeyboardEvent && e.key !== 'Enter') {
            return;
        }

        const input = galleryFolderInput.value;
        await changeFolder(async () => {
            const preference = getGalleryFolderPreference();
            const folder = await getSanitizedFilename(input);
            return {
                folder,
                save() {
                    preference.set(folder);
                    toastr.info(t`Gallery folder changed to ${folder}`);
                },
            };
        }, t`Failed to change gallery folder`);
    };

    const onRestoreFolder = async () => {
        await changeFolder(() => {
            const preference = getGalleryFolderPreference();
            if (!preference.override) throw new Error('No folder override found');
            return { folder: preference.name, save: () => preference.set(preference.name) };
        }, t`Failed to restore gallery folder`);
    };

    const galleryFolderInput = document.createElement('input');
    galleryFolderInput.type = 'text';
    galleryFolderInput.placeholder = t`Folder Name`;
    galleryFolderInput.title = t`Enter a folder name to change the gallery folder`;
    galleryFolderInput.value = url;
    galleryFolderInput.classList.add('text_pole', 'gallery-folder-input', 'flex1');
    galleryFolderInput.addEventListener('keyup', onChangeFolder);

    const galleryFolderAccept = document.createElement('div');
    galleryFolderAccept.classList.add('right_menu_button', 'fa-solid', 'fa-check', 'fa-fw');
    galleryFolderAccept.title = t`Change gallery folder`;
    galleryFolderAccept.addEventListener('click', onChangeFolder);

    const galleryDeleteMode = document.createElement('div');
    galleryDeleteMode.classList.add('right_menu_button', 'fa-solid', 'fa-trash', 'fa-fw');
    galleryDeleteMode.title = t`Delete mode`;
    function setDeleteMode(enabled) {
        deleteModeActive = enabled;
        galleryDeleteMode.classList.toggle('warning', deleteModeActive);
    }
    galleryDeleteMode.addEventListener('click', () => {
        if (!canUseItems()) return;
        setDeleteMode(!deleteModeActive);
        if (deleteModeActive) {
            toastr.info(t`Delete mode is ON. Click on images you want to delete.`);
        }
    });

    const galleryFolderRestore = document.createElement('div');
    galleryFolderRestore.classList.add('right_menu_button', 'fa-solid', 'fa-recycle', 'fa-fw');
    galleryFolderRestore.title = t`Restore gallery folder`;
    galleryFolderRestore.addEventListener('click', onRestoreFolder);

    topBarElement.appendChild(galleryFolderInput);
    topBarElement.appendChild(galleryFolderAccept);
    topBarElement.appendChild(galleryDeleteMode);
    topBarElement.appendChild(galleryFolderRestore);
    newElement.append(topBarElement);

    // Populate the gallery folder input with a list of available folders
    $(galleryFolderInput)
        .autocomplete({
            source: (i, o) => {
                const term = i.term.toLowerCase();
                const filtered = folders.filter(f => f.toLowerCase().includes(term));
                o(filtered);
            },
            select: (e, u) => {
                galleryFolderInput.value = u.item.value;
                void onChangeFolder(e);
                return false;
            },
            minLength: 0,
        })
        .on('focus', () => $(galleryFolderInput).autocomplete('search', ''));

    newElement.append(gallery);
    $('#movingDivs').append(newElement);

    loadMovingUIState();
    newElement.css('display', 'block');
    dragElement(newElement);
    newElement.transition({
        opacity: 1,
        duration: animation_duration,
        easing: animation_easing,
    });

    const dragDropHandler = new DragAndDropHandler('#dragGallery', files => uploadFiles(files));
    const resizeHandler = panelId => {
        if (panelId === id) gallery.nanogallery2('resize');
    };
    eventSource.on('resizeUI', resizeHandler);
    activeGallery = {
        panel: newElement,
        refresh: () => refresh(true),
        dispose() {
            destroyGallery(gallery);
            dragDropHandler.destroy();
            $(galleryFolderInput).autocomplete('destroy');
            eventSource.removeListener('resizeUI', resizeHandler);
        },
        closing: false,
    };
    renderGallery(gallery, items, onThumbnailOpen);
}

/**
 * Finds the stored gallery preference for the selected character.
 */
function getGalleryFolderPreference() {
    const context = SillyTavern.getContext();
    if (context.groupId) {
        throw new Error('Cannot change gallery folder in group chat');
    }
    if (context.characterId === undefined) {
        throw new Error('Character is not selected');
    }
    const avatar = context.characters[context.characterId]?.avatar;
    const name = context.characters[context.characterId]?.name;
    if (!avatar) {
        throw new Error('Character PNG ID is not found');
    }
    const folders = context.extensionSettings.gallery.folders;
    return {
        name,
        override: folders[avatar],
        /** @param {string} folder */
        set(folder) {
            if (folder === name) {
                delete folders[avatar];
            } else {
                folders[avatar] = folder;
            }
            context.saveSettingsDebounced();
        },
    };
}

/**
 * Creates a new draggable image based on a template.
 *
 * This function clones a provided template with the ID 'generic_draggable_template',
 * appends the given image URL, ensures the element has a unique ID,
 * and attaches the element to the body. After appending, it also prevents
 * dragging on the appended image.
 *
 * @param {string} id - A base identifier for the new draggable element.
 * @param {string} url - The URL of the image to be added to the draggable element.
 */
function makeDragImg(id, url) {
    // Step 1: Clone the template content
    const template = document.getElementById('generic_draggable_template');

    if (!(template instanceof HTMLTemplateElement)) {
        console.error('The element is not a <template> tag');
        return;
    }

    const newElement = document.importNode(template.content, true);

    // Step 2: Append the given image
    const mediaElement = isVideo(url)
        ? document.createElement('video')
        : document.createElement('img');
    mediaElement.src = url;
    if (mediaElement instanceof HTMLVideoElement) {
        mediaElement.controls = true;
        mediaElement.autoplay = true;
    }

    let uniqueId = `draggable_${id}`;
    const draggableElem = /** @type {HTMLElement} */ (newElement.querySelector('.draggable'));
    if (draggableElem) {
        draggableElem.appendChild(mediaElement);

        // Find a unique id for the draggable element

        let counter = 1;
        while (document.getElementById(uniqueId)) {
            uniqueId = `draggable_${id}_${counter}`;
            counter++;
        }
        draggableElem.id = uniqueId;

        // Add the galleryImageDraggable to have unique class
        draggableElem.classList.add('galleryImageDraggable');

        // Ensure that the newly added element is displayed as block
        draggableElem.style.display = 'block';
        //and has no padding unlike other non-zoomed-avatar draggables
        draggableElem.style.padding = '0';

        // Add an id to the close button
        // If the close button exists, set related-id
        const closeButton = /** @type {HTMLElement} */ (draggableElem.querySelector('.dragClose'));
        if (closeButton) {
            closeButton.id = `${uniqueId}close`;
            closeButton.dataset.relatedId = uniqueId;
        }

        // Find the .drag-grabber and set its matching unique ID
        const dragGrabber = draggableElem.querySelector('.drag-grabber');
        if (dragGrabber) {
            dragGrabber.id = `${uniqueId}header`; // appending _header to make it match the parent's unique ID
        }
    }

    // Step 3: Attach it to the movingDivs container
    document.getElementById('movingDivs').appendChild(newElement);

    // Step 4: Call dragElement and loadMovingUIState
    const appendedElement = document.getElementById(uniqueId);
    if (appendedElement) {
        var elmntName = $(appendedElement);
        loadMovingUIState();
        dragElement(elmntName);

        // Prevent dragging the image
        $(`#${uniqueId} img`).on('dragstart', (e) => {
            console.log('saw drag on avatar!');
            e.preventDefault();
            return false;
        });
    } else {
        console.error('Failed to append the template content or retrieve the appended content.');
    }
}

/**
 * Sanitizes a given ID to ensure it can be used as an HTML ID.
 * This function replaces spaces and non-word characters with dashes.
 * It also removes any non-ASCII characters.
 * @param {string} id - The ID to be sanitized.
 * @returns {string} - The sanitized ID.
 */
function sanitizeHTMLId(id) {
    // Replace spaces and non-word characters
    id = id.replace(/\s+/g, '-')
        .replace(/[^\x00-\x7F]/g, '-')
        .replace(/\W/g, '');

    return id;
}

/**
 * Processes a list of items (containing URLs) and creates a draggable box for the first item.
 *
 * If the provided list of items is non-empty, it takes the URL of the first item,
 * derives an ID from the URL, and uses the makeDragImg function to create
 * a draggable image element based on that ID and URL.
 *
 * @param {Array} items - A list of items where each item has a responsiveURL method that returns a URL.
 * @param {() => Promise<void>} refresh - Refresh the owning gallery if it is still open.
 * @param {() => boolean} canAct - Check that the clicked folder is still active after confirmation.
 */
function viewWithDragbox(items, refresh, canAct) {
    if (items && items.length > 0) {
        const url = items[0].responsiveURL(); // Get the URL of the clicked image/video
        if (deleteModeActive) {
            Popup.show.confirm(t`Are you sure you want to delete this image?`, url)
                .then(async (confirmed) => {
                    if (!confirmed || !canAct()) {
                        return;
                    }
                    await deleteGalleryItem(url);
                    if (canAct()) await refresh();
                });
        } else {
            // ID should just be the last part of the URL, removing the extension
            const id = sanitizeHTMLId(url.substring(url.lastIndexOf('/') + 1, url.lastIndexOf('.')));
            makeDragImg(id, url);
        }
    }
}


// Registers a simple command for opening the char gallery.
SlashCommandParser.addCommandObject(SlashCommand.fromProps({
    name: 'show-gallery',
    aliases: ['sg'],
    callback: () => {
        showCharGallery();
        return '';
    },
    helpString: 'Shows the gallery.',
}));
SlashCommandParser.addCommandObject(SlashCommand.fromProps({
    name: 'list-gallery',
    aliases: ['lg'],
    callback: listGalleryCommand,
    returns: 'list of images',
    namedArgumentList: [
        SlashCommandNamedArgument.fromProps({
            name: 'char',
            description: 'character name',
            typeList: [ARGUMENT_TYPE.STRING],
            enumProvider: commonEnumProviders.characters('character'),
        }),
        SlashCommandNamedArgument.fromProps({
            name: 'group',
            description: 'group name',
            typeList: [ARGUMENT_TYPE.STRING],
            enumProvider: commonEnumProviders.characters('group'),
        }),
    ],
    helpString: 'List images in the gallery of the current char / group or a specified char / group.',
}));

async function listGalleryCommand(args) {
    try {
        let url = args.char ?? (args.group ? groups.find(it => it.name == args.group)?.id : null) ?? (selected_group || this_chid);
        if (!args.char && !args.group && !selected_group && this_chid !== undefined) {
            url = getGalleryFolder(characters[this_chid]);
        }

        const items = await getGalleryItems(url);
        return JSON.stringify(items.map(it => it.src));
    } catch (err) {
        console.error(err);
    }
    return JSON.stringify([]);
}

function addGalleryWandButton() {
    const showGalleryContainer = document.getElementById('gallery_wand_container') || document.getElementById('extensionsMenu');
    if (!(showGalleryContainer instanceof HTMLElement)) {
        return;
    }
    const showGalleryButton = document.createElement('div');
    showGalleryButton.id = 'show_gallery_wand_button';
    showGalleryButton.classList.add('list-group-item', 'flex-container', 'flexGap5');
    const showGalleryIcon = document.createElement('div');
    showGalleryIcon.classList.add('fa-solid', 'fa-sd-card', 'extensionsMenuExtensionButton');
    const showGalleryText = document.createElement('span');
    showGalleryText.textContent = translate('Show Gallery');
    showGalleryButton.appendChild(showGalleryIcon);
    showGalleryButton.appendChild(showGalleryText);
    showGalleryButton.addEventListener('click', () => {
        showCharGallery();
    });
    showGalleryContainer.appendChild(showGalleryButton);
}

// On extension load, ensure the settings are initialized
export async function init() {
    initSettings();
    eventSource.on(event_types.CHAT_CHANGED, () => closeGallery());
    eventSource.on(event_types.CHARACTER_RENAMED, (oldAvatar, newAvatar) => {
        const context = SillyTavern.getContext();
        const galleryFolder = context.extensionSettings.gallery.folders[oldAvatar];
        if (galleryFolder) {
            context.extensionSettings.gallery.folders[newAvatar] = galleryFolder;
            delete context.extensionSettings.gallery.folders[oldAvatar];
            context.saveSettingsDebounced();
        }
    });
    eventSource.on(event_types.CHARACTER_DELETED, (data) => {
        const avatar = data?.character?.avatar;
        if (!avatar) return;
        const context = SillyTavern.getContext();
        delete context.extensionSettings.gallery.folders[avatar];
        context.saveSettingsDebounced();
    });
    eventSource.on(event_types.CHARACTER_MANAGEMENT_DROPDOWN, (selectedOptionId) => {
        if (selectedOptionId === 'show_char_gallery') {
            showCharGallery();
        }
    });

    // Add an option to the dropdown
    $('#char-management-dropdown').append(
        $('<option>', {
            id: 'show_char_gallery',
            text: translate('Show Gallery'),
        }),
    );
    addGalleryWandButton();
}
