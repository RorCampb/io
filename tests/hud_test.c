#include "../csrc/hud.h"
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>

int main(void){
    Hud hud={0};char lines[HUD_LINE_COUNT][HUD_LINE_LENGTH];hud_reset(&hud);hud_lines(&hud,lines);
    assert(strcmp(lines[0],"-- FPS   SYNC UPS")==0);
    hud.width=1280;
    assert(!hud_contains_point(&hud,1200,18));
    IoWorkerStats worker={.status=1};
    hud_presented(&hud,10.,&worker);
    for(unsigned int i=1;i<=30;i++){
        worker.tick=i/2;worker.snapshot_age_ms=12.;
        hud_presented(&hud,10.+(double)i/60.,&worker);
    }
    assert(hud.measured && fabs(hud.fps-60.)<0.01);
    assert(hud.simulation_hz>25 && hud.simulation_hz<35);
    hud_lines(&hud,lines);
    assert(strncmp(lines[0],"60 FPS   ",9)==0 && strstr(lines[0]," UPS"));
    hud_presented(&hud,12.,&worker);
    assert(hud.fps<1 && hud.simulation_hz==0.);
    hud_lines(&hud,lines);assert(strstr(lines[0],"0 UPS"));
    worker.status=3;hud_presented(&hud,13.,&worker);hud_lines(&hud,lines);
    assert(strstr(lines[0],"STOPPED"));
    hud_presented(&hud,NAN,&worker);assert(isfinite(hud.fps));
    hud_reset(&hud);hud_presented(&hud,20.,NULL);hud_presented(&hud,20.5,NULL);
    assert(hud.fps==2.);hud_lines(&hud,lines);assert(strstr(lines[0],"SYNC"));
    hud_presented(&hud,19.,NULL);assert(!hud.measured);
    // Fast presentation must not disguise a slow or frozen explosion.
    for(unsigned int ticks=0;ticks<=36;ticks+=18){
        hud_reset(&hud);
        worker=(IoWorkerStats){.status=1};hud_presented(&hud,30.,&worker);
        for(unsigned int i=1;i<=36;i++){
            worker.tick=(uint64_t)i*ticks/36;
            hud_presented(&hud,30.+(double)i/144.,&worker);
        }
        hud_lines(&hud,lines);
        char expected[48];
        snprintf(expected,sizeof(expected),"144 FPS   %u UPS",ticks*4);
        assert(strcmp(lines[0],expected)==0);
    }
    puts("PASS: presented FPS, independent simulation rate, stalls, reset, and invalid time");
}
