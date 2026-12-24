within BuildingSimulatorReference;
model Radiator "A radiator of buildings/two-rooms: Buildings.Fluid.HeatExchangers.Radiators.RadiatorEN442_2"
  extends Buildings.Fluid.HeatExchangers.Radiators.RadiatorEN442_2(
    redeclare package Medium = Water,
    nEle = 10,
    Q_flow_nominal = 1000*TwoRooms.radiatorPower[number],
    T_a_nominal = TwoRooms.radiatorWaterIn + 273.15,
    T_b_nominal = TwoRooms.radiatorWaterOut + 273.15,
    TAir_nominal = TwoRooms.radiatorRoom + 273.15,
    n = TwoRooms.radiatorExponent,
    fraRad = TwoRooms.radiatorRadiation/100,
    VWat = TwoRooms.radiatorWaterContent/1000*catalogueKilowatts,
    mDry = TwoRooms.radiatorMetalContent*catalogueKilowatts,
    allowFlowReversal = false,
    energyDynamics = Modelica.Fluid.Types.Dynamics.FixedInitial,
    T_start = TwoRooms.roomSetpoint + 273.15);

  parameter Integer number "1 in the office, 2 in the corner office";
  output Modelica.Units.NonSI.Temperature_degC TReturn = vol[nEle].T - 273.15
    "Water where it leaves the radiator";
  output Modelica.Units.NonSI.Temperature_degC TMean = sum(vol.T)/nEle - 273.15;

protected
  function meanDifference "Logarithmic mean of the differences to a room of 20 degC"
    input Real waterIn;
    input Real waterOut;
    output Real dT;
  algorithm
    dT := (waterIn - waterOut)/log((waterIn - 20)/(waterOut - 20));
  end meanDifference;

  // Water and metal are given for each kW in the catalogue, which is at 75/65 degC (EN 442).
  parameter Real catalogueKilowatts = TwoRooms.radiatorPower[number]
    *(meanDifference(75, 65)/meanDifference(TwoRooms.radiatorWaterIn, TwoRooms.radiatorWaterOut))
    ^TwoRooms.radiatorExponent;
end Radiator;
