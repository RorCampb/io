#ifndef IO_WORKBENCH_UI_H
#define IO_WORKBENCH_UI_H
#include "hud.h"
#include <SDL2/SDL.h>
typedef struct WorkbenchUi {
    Hud hud;IoWorkbenchView view;int width,height,field;
    bool editing,replace,mouse_capture;char input[48];
} WorkbenchUi;
bool workbench_ui_init(WorkbenchUi *ui,IoApp *app,uint16_t port);
void workbench_ui_destroy(WorkbenchUi *ui);
void workbench_ui_refresh(WorkbenchUi *ui,IoApp *app,int width,int height);
bool workbench_ui_event(WorkbenchUi *ui,IoApp *app,const SDL_Event *event);
bool workbench_ui_draw(WorkbenchUi *ui);
bool workbench_ui_quit(WorkbenchUi *ui,IoApp *app,SDL_Window *window);
#endif
