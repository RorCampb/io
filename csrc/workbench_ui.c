#include "workbench_ui.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Widget {float x,y,w,h;int type,index,field;char label[64];bool active;} Widget;
enum {MODE=1,SELECT,FIELD,ACTION};
static size_t layout(const WorkbenchUi *u,Widget *w){
    size_t n=0;float right=u->width-306.f;
    const char *modes[]={"OBJECTS","LIGHTS","CAMERA"};
    for(int i=0;i<3;i++){w[n]=(Widget){12+i*66.f,42,62,26,MODE,i,-1,"",true};snprintf(w[n++].label,64,"%s",modes[i]);}
    w[n++]=(Widget){12,80,92,26,ACTION,1,-1,"UNDO",true};w[n++]=(Widget){112,80,92,26,ACTION,2,-1,"REDO",true};
    w[n++]=(Widget){12,112,92,26,ACTION,3,-1,"SAVE",true};w[n++]=(Widget){112,112,92,26,ACTION,4,-1,"APPLY",true};
    w[n++]=(Widget){12,144,92,26,ACTION,5,-1,"RELOAD",true};w[n++]=(Widget){112,144,92,26,ACTION,6,-1,"STOP VIEW",u->view.preview!=0};
    for(unsigned i=0;i<8;i++){unsigned index=u->view.selected/8*8+i;if(index>=u->view.count)break;
        w[n]=(Widget){12,205+i*32.f,192,28,SELECT,(int)index,-1,"",true};snprintf(w[n++].label,64,"%.22s",u->view.names[i]);}
    w[n++]=(Widget){12,472,92,26,SELECT,(int)(u->view.selected>=8?u->view.selected/8*8-8:0),-1,"PREV",u->view.selected>=8};
    w[n++]=(Widget){112,472,92,26,SELECT,(int)((u->view.selected/8+1)*8),-1,"NEXT",(u->view.selected/8+1)*8<u->view.count};
    if(u->view.category==0){w[n++]=(Widget){12,516,192,28,ACTION,7,-1,"DUPLICATE OBJECT",u->view.count>0};w[n++]=(Widget){12,550,192,28,ACTION,9,-1,"REMOVE OBJECT",u->view.count>0};w[n++]=(Widget){12,584,192,28,ACTION,10,-1,"ADD OBJECT",true};}
    if(u->view.category==1)w[n++]=(Widget){12,516,192,28,ACTION,8,-1,"ADD POINT LIGHT",true};
    for(unsigned f=0;f<u->view.field_count && f<16;f++){
        float y=105+f*31.f;w[n]=(Widget){right+158,y,86,25,FIELD,0,(int)f,"",true};
        snprintf(w[n++].label,64,"%.3f",u->view.values[f]);w[n++]=(Widget){right+246,y,23,25,FIELD,1,(int)f,"-",true};w[n++]=(Widget){right+271,y,23,25,FIELD,2,(int)f,"+",true};
    }
    return n;
}
static bool finish(WorkbenchUi *u,IoApp *app,bool accept){
    if(accept){char *end;float value=strtof(u->input,&end);if(end==u->input||*end||!isfinite(value))return false;
        if(!io_app_workbench_edit(app,(uint32_t)u->field,value))return false;}
    u->editing=false;SDL_StopTextInput();return true;
}
bool workbench_ui_init(WorkbenchUi *u,IoApp *app,uint16_t port){
    *u=(WorkbenchUi){0};return io_app_workbench_enable(app,port)&&hud_init(&u->hud)&&io_app_workbench_view(app,&u->view);
}
void workbench_ui_destroy(WorkbenchUi *u){SDL_StopTextInput();hud_destroy(&u->hud);}
void workbench_ui_refresh(WorkbenchUi *u,IoApp *app,int width,int height){u->width=width;u->height=height;io_app_workbench_view(app,&u->view);}
bool workbench_ui_event(WorkbenchUi *u,IoApp *app,const SDL_Event *e){
    if(e->type==SDL_WINDOWEVENT&&e->window.event==SDL_WINDOWEVENT_FOCUS_LOST){if(u->editing)finish(u,app,false);u->mouse_capture=false;}
    if(e->type==SDL_TEXTINPUT&&u->editing){if(u->replace){u->input[0]=0;u->replace=false;}size_t len=strlen(u->input);
        for(size_t i=0;e->text.text[i]&&len+1<sizeof(u->input);i++){char c=e->text.text[i];if((c>='0'&&c<='9')||c=='-'||c=='.'||c=='e'||c=='+')u->input[len++]=c;}u->input[len]=0;return true;}
    if(e->type==SDL_KEYDOWN){SDL_Keycode key=e->key.keysym.sym;if(u->editing){if(key==SDLK_ESCAPE)finish(u,app,false);else if(key==SDLK_RETURN||key==SDLK_KP_ENTER)finish(u,app,true);
            else if(key==SDLK_BACKSPACE){size_t n=strlen(u->input);if(u->replace)n=1;if(n)u->input[n-1]=0;u->replace=false;}return true;}
        if(!e->key.repeat&&key==SDLK_F5){io_app_workbench_action(app,4);return true;}
        if(e->key.keysym.mod&(KMOD_GUI|KMOD_CTRL)){uint32_t a=key==SDLK_s?3:key==SDLK_z?((e->key.keysym.mod&KMOD_SHIFT)?2:1):0;if(a){io_app_workbench_action(app,a);return true;}}
        if(key==SDLK_w||key==SDLK_a||key==SDLK_s||key==SDLK_d||key==SDLK_q||key==SDLK_e||key==SDLK_n||key==SDLK_TAB)return true;
    }
    if(e->type==SDL_KEYUP&&u->editing)return true;
    int x,y;SDL_GetMouseState(&x,&y);if(e->type==SDL_MOUSEBUTTONDOWN||e->type==SDL_MOUSEBUTTONUP){x=e->button.x;y=e->button.y;}if(e->type==SDL_MOUSEMOTION){x=e->motion.x;y=e->motion.y;}
    bool panel=x<216||x>=u->width-318||y<32||y>=u->height-62;
    if(e->type==SDL_MOUSEBUTTONDOWN){if(u->editing&&!finish(u,app,true))return true;u->mouse_capture=panel;if(!panel)return false;
        if(e->button.button!=SDL_BUTTON_LEFT)return true;Widget widgets[80];size_t n=layout(u,widgets);
        for(size_t i=0;i<n;i++){Widget *w=&widgets[i];if(!w->active||x<w->x||x>=w->x+w->w||y<w->y||y>=w->y+w->h)continue;
            if(w->type==MODE)io_app_workbench_mode(app,(uint32_t)w->index);
            else if(w->type==SELECT)io_app_workbench_select(app,(uint32_t)w->index);
            else if(w->type==ACTION)io_app_workbench_action(app,(uint32_t)w->index);
            else if(w->index){float step=strstr(u->view.labels[w->field],"SHADOW")?1.f:.25f;io_app_workbench_edit(app,(uint32_t)w->field,u->view.values[w->field]+step*(w->index==1?-1:1));}
            else{u->field=w->field;u->editing=true;u->replace=true;snprintf(u->input,sizeof(u->input),"%.4f",u->view.values[w->field]);SDL_StartTextInput();}break;}
        io_app_workbench_view(app,&u->view);return true;}
    if(e->type==SDL_MOUSEBUTTONUP){bool captured=u->mouse_capture;u->mouse_capture=false;return captured;}
    if(e->type==SDL_MOUSEMOTION)return u->mouse_capture||panel;
    if(e->type==SDL_MOUSEWHEEL)return panel||u->editing;return false;
}
static void element(HudElement *e,float x,float y,float w,float h,const char *text,bool accent){
    *e=(HudElement){.x=x,.y=y,.w=w,.h=h,.scale=1.35f,.color={.83f,.89f,.87f,1}};
    if(!text){e->color[0]=.045f;e->color[1]=.075f;e->color[2]=.085f;e->color[3]=.98f;}else snprintf(e->text,64,"%.63s",text);
    if(accent){e->color[0]=.98f;e->color[1]=.77f;e->color[2]=.25f;}
}
bool workbench_ui_draw(WorkbenchUi *u){
    HudElement e[180];size_t n=0;element(&e[n++],0,0,216,u->height,NULL,false);element(&e[n++],u->width-318,0,318,u->height,NULL,false);
    element(&e[n++],216,0,u->width-534,32,NULL,false);element(&e[n++],216,u->height-62,u->width-534,62,NULL,false);
    element(&e[n++],12,14,0,0,"IO / SCENE EDITOR",true);element(&e[n++],232,12,0,0,"EDIT DRAFT / F5 APPLY TO PREVIEW",true);
    element(&e[n++],12,184,0,0,u->view.category==0?"OBJECTS":u->view.category==1?"LIGHTS":"CAMERA",true);
    element(&e[n++],u->width-306,18,0,0,u->view.selected_name,true);element(&e[n++],u->width-306,45,0,0,u->view.dirty?"UNSAVED DRAFT":"SAVED DOCUMENT",u->view.dirty);
    for(unsigned f=0;f<u->view.field_count&&f<16;f++)element(&e[n++],u->width-306,113+f*31.f,0,0,u->view.labels[f],false);
    element(&e[n++],u->width-306,640,0,0,"CLICK VALUE / ENTER APPLY",false);
    element(&e[n++],232,u->height-48,0,0,"DRAG ORBIT / RIGHT DRAG PAN / SCROLL ZOOM",false);
    char status[64];int available=(int)fmaxf(1,(u->width-550)/8.1f);snprintf(status,sizeof(status),"%.*s",available,u->view.status);element(&e[n++],232,u->height-24,0,0,status,true);
    Widget widgets[80];size_t count=layout(u,widgets);for(size_t i=0;i<count;i++){
        Widget *w=&widgets[i];bool selected=(w->type==SELECT&&(unsigned)w->index==u->view.selected)||(w->type==MODE&&(unsigned)w->index==u->view.category);
        bool typing=u->editing&&w->type==FIELD&&w->field==u->field&&!w->index;
        element(&e[n],w->x,w->y,w->w,w->h,NULL,false);e[n].color[0]=selected||typing?.25f:.10f;e[n].color[1]=selected||typing?.22f:.15f;e[n++].color[2]=.16f;
        char label[64];snprintf(label,sizeof(label),"%.*s",w->field>=0?10:63,typing?u->input:w->label);
        element(&e[n],w->x+6,w->y+8,0,0,label,selected||typing);e[n].scale=w->field>=0?1.2f:1.3f;if(!w->active)e[n].color[3]=.3f;n++;
    }
    return hud_draw_elements(&u->hud,u->width,u->height,e,n);
}
bool workbench_ui_quit(WorkbenchUi *u,IoApp *app,SDL_Window *window){
    if(u->editing&&!finish(u,app,true))return false;io_app_workbench_view(app,&u->view);if(!u->view.dirty)return true;
    const SDL_MessageBoxButtonData buttons[]={{SDL_MESSAGEBOX_BUTTON_ESCAPEKEY_DEFAULT,0,"Cancel"},{0,1,"Discard"},{SDL_MESSAGEBOX_BUTTON_RETURNKEY_DEFAULT,2,"Save"}};
    SDL_MessageBoxData box={SDL_MESSAGEBOX_WARNING,window,"Unsaved scene","Save changes before closing?",3,buttons,NULL};int choice=0;
    if(SDL_ShowMessageBox(&box,&choice)!=0)return false;return choice==1||(choice==2&&io_app_workbench_action(app,3));
}
