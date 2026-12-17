#include "board.h"
#define PMU_AFTER_INIT() configure_cell()
static void configure_cell();
#include "../common/axp2101_power.inc"

// This panel's protected single-cell pack is rated for 500 mA CC and 4.2 V CV.
void power_charge_report() {
    const auto current = pmu.getChargerConstantCurr();
    const auto voltage = pmu.getChargeTargetVoltage();
    const bool ok = current == XPOWERS_AXP2101_CHG_CUR_500MA && voltage == XPOWERS_AXP2101_CHG_VOL_4V2;
    Serial.printf("AXP2101 ICC[0x62]=0x%02X CV[0x64]=0x%02X %s\n", current, voltage,
                  ok ? "500 mA, 4.2 V verified" : "charge settings NOT verified");
}
static void configure_cell() {
    const bool current_set = pmu.setChargerConstantCurr(XPOWERS_AXP2101_CHG_CUR_500MA);
    const bool voltage_set = pmu.setChargeTargetVoltage(XPOWERS_AXP2101_CHG_VOL_4V2);
    if (!current_set || !voltage_set)
        Serial.println("AXP2101 charge configuration failed");
    power_charge_report();
}
