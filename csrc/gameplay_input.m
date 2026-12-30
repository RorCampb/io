#import <AppKit/AppKit.h>
#include "input.h"

void input_prepare_gameplay(void) {
    // SDL2 enables text composition on desktop. Movement uses key events
    // and held scancodes only. Editors manage their own text fields.
    SDL_StopTextInput();

    // AppKit can synchronously populate Services while matching an ordinary
    // key-down against menu shortcuts. Gameplay has no Services selection.
    @autoreleasepool {
        NSMenu *services = NSApp.servicesMenu;
        NSMenu *menu = services.supermenu;
        if (!menu) return;
        NSInteger index = [menu indexOfItemWithSubmenu:services];
        if (index < 0) return;
        [menu removeItemAtIndex:index];
        NSApp.servicesMenu = nil;
        if (index > 0 && index < menu.numberOfItems &&
            [menu itemAtIndex:index - 1].isSeparatorItem && [menu itemAtIndex:index].isSeparatorItem)
            [menu removeItemAtIndex:index];
    }
}
