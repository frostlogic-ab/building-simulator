within BuildingSimulatorReference;
model Wheel "Heat recovery wheel at its size: Buildings.Fluid.HeatExchangers.ThermalWheels.Sensible.SpeedControlled"
  extends Buildings.Fluid.HeatExchangers.ThermalWheels.Sensible.SpeedControlled(
    redeclare package Medium = Air,
    per = data,
    allowFlowReversal1 = false,
    allowFlowReversal2 = false);

protected
  parameter Real NTU = Building.heatRecovery/(100 - Building.heatRecovery)
    "Number of transfer units of a balanced counterflow exchanger";
  // The same wheel with 75% of the flow, so NTU/0.75. The library calls this
  // the part load effectiveness.
  parameter Buildings.Fluid.HeatExchangers.ThermalWheels.Data.ASHRAE data(
    have_latHEX = false,
    mSup_flow_nominal = airMassFlow,
    mExh_flow_nominal = airMassFlow,
    dpSup_nominal = 0,
    dpExh_nominal = 0,
    epsSen_nominal = Building.heatRecovery/100,
    epsSenPL = NTU/(NTU + 0.75));
end Wheel;
